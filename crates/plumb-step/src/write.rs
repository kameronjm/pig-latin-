//! STEP Part 21 writer.

use crate::codec::{encode_string, format_real};
use crate::{Entity, EntityId, StepFile, Value};
use std::fmt::Write as _;
use std::io;

/// Approximate size of each chunk handed to the sink.
const CHUNK: usize = 64 * 1024;

impl StepFile {
    /// Renders the whole file, handing it to `sink` in chunks in file order.
    pub(crate) fn render(&self, sink: &mut dyn FnMut(&str) -> io::Result<()>) -> io::Result<()> {
        let mut buf = String::with_capacity(CHUNK + 1024);
        buf.push_str("ISO-10303-21;\nHEADER;\n");
        for entity in &self.header {
            render_entity(&mut buf, None, entity);
            buf.push('\n');
        }
        buf.push_str("ENDSEC;\nDATA;\n");
        for entity in self.iter() {
            render_entity(&mut buf, Some(entity.id), entity);
            buf.push('\n');
            if buf.len() >= CHUNK {
                sink(&buf)?;
                buf.clear();
            }
        }
        buf.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        sink(&buf)
    }
}

/// Appends one instance line body (without the trailing newline).
fn render_entity(out: &mut String, id: Option<EntityId>, entity: &Entity) {
    if let Some(id) = id {
        let _ = write!(out, "#{id}=");
    }
    if entity.extra_parts.is_empty() {
        out.push_str(&entity.type_name);
        render_list(out, &entity.args);
    } else {
        out.push('(');
        out.push_str(&entity.type_name);
        render_list(out, &entity.args);
        for (name, args) in &entity.extra_parts {
            out.push_str(name);
            render_list(out, args);
        }
        out.push(')');
    }
    out.push(';');
}

/// `(a,b,c)` with no spaces.
fn render_list(out: &mut String, items: &[Value]) {
    out.push('(');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        render_value(out, item);
    }
    out.push(')');
}

fn render_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push('$'),
        Value::Derived => out.push('*'),
        Value::Integer(i) => {
            let _ = write!(out, "{i}");
        }
        Value::Real(x) => out.push_str(&format_real(*x)),
        Value::String(s) => out.push_str(&encode_string(s)),
        Value::Enum(name) => {
            out.push('.');
            out.push_str(name);
            out.push('.');
        }
        Value::Ref(id) => {
            let _ = write!(out, "#{id}");
        }
        Value::Binary(text) => {
            out.push('"');
            out.push_str(text);
            out.push('"');
        }
        Value::List(items) => render_list(out, items),
        Value::Typed(name, inner) => {
            out.push_str(name);
            out.push('(');
            render_value(out, inner);
            out.push(')');
        }
    }
}
