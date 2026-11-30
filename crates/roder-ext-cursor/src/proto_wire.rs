//! Low-level protobuf wire encoding and decoding primitives for Cursor's
//! `agent.v1` messages.

#[derive(Debug, Clone)]
pub(super) enum ProtoValue {
    Varint(u64),
    Fixed64(u64),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone)]
pub(super) struct ProtoField {
    pub(super) no: u32,
    pub(super) value: ProtoValue,
}

pub(crate) fn proto_message(parts: Vec<Vec<u8>>) -> Vec<u8> {
    let size = parts.iter().map(Vec::len).sum();
    let mut output = Vec::with_capacity(size);
    for part in parts {
        output.extend_from_slice(&part);
    }
    output
}

pub(crate) fn proto_field_string(no: u32, value: &str) -> Vec<u8> {
    proto_field_bytes(no, value.as_bytes().to_vec())
}

pub(crate) fn proto_field_bytes(no: u32, bytes: Vec<u8>) -> Vec<u8> {
    let mut out = encode_varint(((no << 3) | 2) as u64);
    out.extend_from_slice(&encode_varint(bytes.len() as u64));
    out.extend_from_slice(&bytes);
    out
}

pub(crate) fn proto_field_varint(no: u32, value: u64) -> Vec<u8> {
    let mut out = encode_varint((no << 3) as u64);
    out.extend_from_slice(&encode_varint(value));
    out
}

/// Encode a 64-bit double field (wire type 1, fixed64 little-endian). Used for
/// `google.protobuf.Value.number_value`.
pub(crate) fn proto_field_double(no: u32, value: f64) -> Vec<u8> {
    let mut out = encode_varint(((no << 3) | 1) as u64);
    out.extend_from_slice(&value.to_bits().to_le_bytes());
    out
}

pub(crate) fn submessage(bytes: &[u8], no: u32) -> Option<Vec<u8>> {
    decode_fields_safe(bytes)
        .iter()
        .find_map(|field| bytes_field(field, no).cloned())
}

/// Decode a scalar `string`/`bytes` field as UTF-8 (lossy). Unlike
/// [`bytes_field_as_string`] this does not apply the printable-text heuristic,
/// because file contents and commands are read from known scalar field numbers.
pub(crate) fn scalar_string(bytes: &[u8], no: u32) -> Option<String> {
    decode_fields_safe(bytes).iter().find_map(|field| {
        bytes_field(field, no).map(|value| String::from_utf8_lossy(value).into_owned())
    })
}

/// Decode a scalar varint field.
pub(crate) fn scalar_u64(bytes: &[u8], no: u32) -> Option<u64> {
    decode_fields_safe(bytes)
        .iter()
        .find_map(|field| match &field.value {
            ProtoValue::Varint(value) if field.no == no => Some(*value),
            _ => None,
        })
}

pub(super) fn bytes_field(field: &ProtoField, no: u32) -> Option<&Vec<u8>> {
    match &field.value {
        ProtoValue::Bytes(value) if field.no == no => Some(value),
        _ => None,
    }
}

pub(super) fn decode_fields_safe(bytes: &[u8]) -> Vec<ProtoField> {
    decode_fields(bytes).unwrap_or_default()
}

fn decode_fields(bytes: &[u8]) -> anyhow::Result<Vec<ProtoField>> {
    let mut fields = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let (tag, next) = read_varint(bytes, offset)?;
        offset = next;
        let no = (tag >> 3) as u32;
        let wt = (tag & 7) as u8;
        match wt {
            0 => {
                let (value, next) = read_varint(bytes, offset)?;
                offset = next;
                fields.push(ProtoField {
                    no,
                    value: ProtoValue::Varint(value),
                });
            }
            2 => {
                let (len, next) = read_varint(bytes, offset)?;
                offset = next;
                let len = usize::try_from(len)
                    .map_err(|_| anyhow::anyhow!("protobuf field length exceeds usize"))?;
                let end = offset
                    .checked_add(len)
                    .ok_or_else(|| anyhow::anyhow!("protobuf length-delimited field overflows"))?;
                if end > bytes.len() {
                    anyhow::bail!("protobuf length-delimited field exceeds payload size");
                }
                fields.push(ProtoField {
                    no,
                    value: ProtoValue::Bytes(bytes[offset..end].to_vec()),
                });
                offset = end;
            }
            1 => {
                let start = offset;
                offset = offset
                    .checked_add(8)
                    .filter(|next| *next <= bytes.len())
                    .ok_or_else(|| {
                        anyhow::anyhow!("protobuf fixed64 field exceeds payload size")
                    })?;
                fields.push(ProtoField {
                    no,
                    value: ProtoValue::Fixed64(u64::from_le_bytes(
                        bytes[start..offset].try_into().unwrap(),
                    )),
                });
            }
            5 => {
                offset = offset
                    .checked_add(4)
                    .filter(|next| *next <= bytes.len())
                    .ok_or_else(|| {
                        anyhow::anyhow!("protobuf fixed32 field exceeds payload size")
                    })?;
            }
            other => anyhow::bail!("unsupported protobuf wire type {other}"),
        }
    }
    Ok(fields)
}

fn read_varint(bytes: &[u8], mut offset: usize) -> anyhow::Result<(u64, usize)> {
    let mut value = 0u64;
    let mut shift = 0u32;
    while offset < bytes.len() {
        let byte = bytes[offset];
        offset += 1;
        if shift >= 64 {
            anyhow::bail!("protobuf varint exceeds 64 bits");
        }
        let chunk = u64::from(byte & 0x7f);
        if shift == 63 && chunk > 1 {
            anyhow::bail!("protobuf varint exceeds 64 bits");
        }
        value |= chunk << shift;
        if byte & 0x80 == 0 {
            return Ok((value, offset));
        }
        shift += 7;
        if shift >= 64 {
            anyhow::bail!("protobuf varint exceeds 64 bits");
        }
    }
    anyhow::bail!("unexpected end of protobuf varint")
}

fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push(((value & 0x7f) as u8) | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}
