//! Bundle <-> tar of Parquet files.

use std::io::{Cursor, Read};
use std::sync::Arc;

use arrow::datatypes::{DataType, FieldRef, Schema};
use arrow::record_batch::RecordBatch;
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::{Compression, Encoding, ZstdLevel};
use parquet::schema::types::ColumnPath;
use parquet::file::properties::WriterProperties;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_arrow::schema::{SchemaLike, TracingOptions};

use crate::{Bundle, FORMAT_VERSION, Manifest, TABLES};

/// Largest single tar entry accepted when reading (a 40-minute match is about 15 MB).
const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum BundleError {
    #[error("bundle format version {0} is not supported (expected {FORMAT_VERSION})")]
    Version(u32),
    #[error("unexpected file in bundle: {0}")]
    UnexpectedEntry(String),
    #[error("missing file in bundle: {0}")]
    Missing(String),
    #[error("table {table}: columns {found:?} don't match the format {expected:?}")]
    Schema { table: String, expected: Vec<String>, found: Vec<String> },
    #[error("bundle entry too large: {0}")]
    TooLarge(String),
    #[error("arrow: {0}")]
    Arrow(#[from] arrow::error::ArrowError),
    #[error("parquet: {0}")]
    Parquet(#[from] parquet::errors::ParquetError),
    #[error("serde_arrow: {0}")]
    SerdeArrow(#[from] serde_arrow::Error),
    #[error("manifest: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

fn fields_of<T: Serialize + DeserializeOwned>() -> Result<Vec<FieldRef>, BundleError> {
    let opts = TracingOptions::default().allow_null_fields(true);
    Ok(Vec::<FieldRef>::from_type::<T>(opts)?)
}

fn write_table<T: Serialize + DeserializeOwned>(rows: &[T]) -> Result<Vec<u8>, BundleError> {
    let fields = fields_of::<T>()?;
    let schema = Arc::new(Schema::new(fields.clone()));
    let batch = if rows.is_empty() {
        RecordBatch::new_empty(schema.clone())
    } else {
        serde_arrow::to_record_batch(&fields, &rows)?
    };
    // Floats compress far better split by byte; sorted integers as deltas.
    let mut props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::try_new(9)?))
        .set_created_by(format!("vrf-share bundle v{FORMAT_VERSION}"));
    for f in schema.fields() {
        let col = ColumnPath::from(f.name().as_str());
        let enc = match f.data_type() {
            DataType::Float32 | DataType::Float64 => Some(Encoding::BYTE_STREAM_SPLIT),
            DataType::UInt32 | DataType::Int32 | DataType::UInt16 => Some(Encoding::DELTA_BINARY_PACKED),
            _ => None,
        };
        if let Some(enc) = enc {
            props = props.set_column_dictionary_enabled(col.clone(), false).set_column_encoding(col, enc);
        }
    }
    let props = props.build();
    let mut out = Vec::new();
    let mut w = ArrowWriter::try_new(&mut out, schema, Some(props))?;
    w.write(&batch)?;
    w.close()?;
    Ok(out)
}

fn read_table<T: Serialize + DeserializeOwned>(name: &str, bytes: Vec<u8>) -> Result<Vec<T>, BundleError> {
    let expected: Vec<String> = fields_of::<T>()?.iter().map(|f| f.name().clone()).collect();
    let reader = ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::from(bytes))?.build()?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch?;
        let found: Vec<String> = batch.schema().fields().iter().map(|f| f.name().clone()).collect();
        if found != expected {
            return Err(BundleError::Schema { table: name.into(), expected, found });
        }
        out.extend(serde_arrow::from_record_batch::<Vec<T>>(&batch)?);
    }
    Ok(out)
}

fn append(tar: &mut tar::Builder<Vec<u8>>, name: &str, data: &[u8]) -> Result<(), BundleError> {
    let mut h = tar::Header::new_gnu();
    h.set_size(data.len() as u64);
    h.set_mode(0o644);
    h.set_mtime(0); // no dates in a bundle
    h.set_cksum();
    tar.append_data(&mut h, name, data)?;
    Ok(())
}

/// Serialise a bundle. Deterministic for a given bundle: no timestamps, fixed order.
pub fn to_tar(b: &Bundle) -> Result<Vec<u8>, BundleError> {
    let mut tar = tar::Builder::new(Vec::new());
    append(&mut tar, "manifest.json", &serde_json::to_vec_pretty(&b.manifest)?)?;
    macro_rules! t {
        ($field:ident) => {
            append(&mut tar, concat!(stringify!($field), ".parquet"), &write_table(&b.$field)?)?
        };
    }
    t!(players);
    t!(rounds);
    t!(movement);
    t!(kills);
    t!(damage);
    t!(casts);
    t!(cast_effects);
    t!(equips);
    t!(economy);
    t!(spike);
    Ok(tar.into_inner()?)
}

/// Parse and strictly check the layout: exactly the known files, exactly the known columns.
pub fn from_tar(data: &[u8]) -> Result<Bundle, BundleError> {
    let mut files: std::collections::BTreeMap<String, Vec<u8>> = Default::default();
    let mut ar = tar::Archive::new(Cursor::new(data));
    for entry in ar.entries()? {
        let entry = entry?;
        let name = entry.path()?.to_string_lossy().into_owned();
        let known = name == "manifest.json"
            || TABLES.iter().any(|t| name.strip_suffix(".parquet") == Some(*t));
        if !known || files.contains_key(&name) {
            return Err(BundleError::UnexpectedEntry(name));
        }
        if entry.header().size()? > MAX_ENTRY_BYTES {
            return Err(BundleError::TooLarge(name));
        }
        let mut buf = Vec::new();
        entry.take(MAX_ENTRY_BYTES).read_to_end(&mut buf)?;
        files.insert(name, buf);
    }
    let mut take = |n: &str| files.remove(n).ok_or_else(|| BundleError::Missing(n.into()));
    let manifest: Manifest = serde_json::from_slice(&take("manifest.json")?)?;
    if manifest.format_version != FORMAT_VERSION {
        return Err(BundleError::Version(manifest.format_version));
    }
    macro_rules! t {
        ($field:ident) => {
            read_table(stringify!($field), take(concat!(stringify!($field), ".parquet"))?)?
        };
    }
    Ok(Bundle {
        manifest,
        players: t!(players),
        rounds: t!(rounds),
        movement: t!(movement),
        kills: t!(kills),
        damage: t!(damage),
        casts: t!(casts),
        cast_effects: t!(cast_effects),
        equips: t!(equips),
        economy: t!(economy),
        spike: t!(spike),
    })
}
