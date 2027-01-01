//! Strongly typed UI Message Stream v1 wire chunks and SSE framing.

mod chunk;
mod serde_wire;
mod sse;
mod wire_convert;
mod wire_into;
mod wire_types;

pub use chunk::UiStreamChunk;
pub use sse::{
    encode_sse_events, format_sse_chunk, format_sse_done, parse_sse_data_line, SSE_CONTENT_TYPE,
    SSE_DONE, SSE_STREAM_HEADER,
};
