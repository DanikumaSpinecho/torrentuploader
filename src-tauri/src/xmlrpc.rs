//! XML-RPC minimal : construction des appels et lecture des réponses de rTorrent.

use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Clone, PartialEq)]
pub enum Xv {
    Str(String),
    Int(i64),
    Bool(bool),
    Double(f64),
    Array(Vec<Xv>),
    Struct(Vec<(String, Xv)>),
    Nil,
}

impl Xv {
    pub fn as_str(&self) -> String {
        match self {
            Xv::Str(s) => s.clone(),
            Xv::Int(i) => i.to_string(),
            Xv::Bool(b) => (if *b { "1" } else { "0" }).into(),
            Xv::Double(d) => d.to_string(),
            _ => String::new(),
        }
    }
    pub fn as_array(&self) -> Option<&Vec<Xv>> {
        match self {
            Xv::Array(a) => Some(a),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum XmlRpcError {
    Fault(String),
    Malformed(String),
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn call(method: &str, params: &[&str]) -> String {
    let mut out = format!("<?xml version='1.0'?>\n<methodCall>\n<methodName>{}</methodName>\n<params>\n", escape(method));
    for p in params {
        out.push_str(&format!("<param>\n<value><string>{}</string></value>\n</param>\n", escape(p)));
    }
    out.push_str("</params>\n</methodCall>\n");
    out
}

enum Frame {
    Array(Vec<Xv>),
    Struct(Vec<(String, Xv)>, Option<String>),
}

/// Lit une `methodResponse` : valeur unique ou faute (`fault`).
pub fn parse_response(text: &str) -> Result<Xv, XmlRpcError> {
    let mut reader = Reader::from_str(text);
    let mut stack: Vec<Frame> = Vec::new();
    let mut result: Option<Xv> = None;
    let mut in_fault = false;
    let mut tag = String::new(); // type scalaire en cours
    let mut text_buf = String::new();
    let mut in_value = false;
    let mut in_name = false;
    let mut value_had_type = false;

    fn push(stack: &mut [Frame], result: &mut Option<Xv>, v: Xv) {
        match stack.last_mut() {
            Some(Frame::Array(items)) => items.push(v),
            Some(Frame::Struct(items, name)) => items.push((name.take().unwrap_or_default(), v)),
            None => *result = Some(v),
        }
    }

    loop {
        match reader.read_event() {
            Err(e) => return Err(XmlRpcError::Malformed(e.to_string())),
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                match name.as_str() {
                    "fault" => in_fault = true,
                    "value" => {
                        in_value = true;
                        value_had_type = false;
                        text_buf.clear();
                    }
                    "array" => {
                        value_had_type = true;
                        stack.push(Frame::Array(vec![]));
                    }
                    "struct" => {
                        value_had_type = true;
                        stack.push(Frame::Struct(vec![], None));
                    }
                    "name" => {
                        in_name = true;
                        text_buf.clear();
                    }
                    "string" | "i4" | "i8" | "int" | "boolean" | "double" | "base64" | "dateTime.iso8601" => {
                        value_had_type = true;
                        tag = name;
                        text_buf.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                match name.as_str() {
                    "string" => {
                        value_had_type = true;
                        push(&mut stack, &mut result, Xv::Str(String::new()));
                    }
                    "nil" => {
                        value_had_type = true;
                        push(&mut stack, &mut result, Xv::Nil);
                    }
                    "array" => {
                        value_had_type = true;
                        push(&mut stack, &mut result, Xv::Array(vec![]));
                    }
                    "value" => push(&mut stack, &mut result, Xv::Str(String::new())),
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => {
                let s = t.decode().map_err(|e| XmlRpcError::Malformed(e.to_string()))?;
                text_buf.push_str(&s);
            }
            Ok(Event::GeneralRef(r)) => {
                let name = String::from_utf8_lossy(r.as_ref()).into_owned();
                let ch = match name.as_str() {
                    "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'),
                    "quot" => Some('"'), "apos" => Some('\''),
                    n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
                    n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(c) = ch {
                    text_buf.push(c);
                }
            }
            Ok(Event::CData(t)) => text_buf.push_str(&String::from_utf8_lossy(&t)),
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                match name.as_str() {
                    "name" => {
                        in_name = false;
                        if let Some(Frame::Struct(_, n)) = stack.last_mut() {
                            *n = Some(text_buf.trim().to_string());
                        }
                    }
                    "string" | "base64" | "dateTime.iso8601" if tag == name => {
                        push(&mut stack, &mut result, Xv::Str(std::mem::take(&mut text_buf)));
                        tag.clear();
                    }
                    "i4" | "i8" | "int" if tag == name => {
                        let n = text_buf.trim().parse().map_err(|_| XmlRpcError::Malformed("entier illisible".into()))?;
                        push(&mut stack, &mut result, Xv::Int(n));
                        tag.clear();
                    }
                    "boolean" if tag == name => {
                        push(&mut stack, &mut result, Xv::Bool(text_buf.trim() == "1"));
                        tag.clear();
                    }
                    "double" if tag == name => {
                        push(&mut stack, &mut result, Xv::Double(text_buf.trim().parse().unwrap_or(0.0)));
                        tag.clear();
                    }
                    "array" => {
                        if let Some(Frame::Array(items)) = stack.pop() {
                            push(&mut stack, &mut result, Xv::Array(items));
                        }
                    }
                    "struct" => {
                        if let Some(Frame::Struct(items, _)) = stack.pop() {
                            push(&mut stack, &mut result, Xv::Struct(items));
                        }
                    }
                    "value" => {
                        // <value>texte</value> sans type = chaîne
                        if in_value && !value_had_type && !in_name {
                            push(&mut stack, &mut result, Xv::Str(std::mem::take(&mut text_buf)));
                        }
                        in_value = false;
                        value_had_type = true;
                    }
                    _ => {}
                }
            }
            Ok(_) => {}
        }
    }
    let value = result.ok_or_else(|| XmlRpcError::Malformed("réponse vide".into()))?;
    if in_fault {
        let msg = match &value {
            Xv::Struct(items) => items.iter().find(|(k, _)| k == "faultString").map(|(_, v)| v.as_str()).unwrap_or_default(),
            other => other.as_str(),
        };
        return Err(XmlRpcError::Fault(msg));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appel_echappe() {
        let c = call("d.multicall2", &["", "main", "d.name="]);
        assert!(c.contains("<methodName>d.multicall2</methodName>") && c.contains("<string>d.name=</string>"));
        assert!(call("x", &["a<b&c"]).contains("a&lt;b&amp;c"));
    }

    #[test]
    fn reponse_tableau_imbrique() {
        let xml = "<?xml version='1.0'?><methodResponse><params><param><value><array><data>\
            <value><array><data><value><string>S%C3%A9ries</string></value><value><string>/d/a&amp;b</string></value>\
            <value><i8>1</i8></value><value></value></data></array></value>\
            </data></array></value></param></params></methodResponse>";
        let v = parse_response(xml).unwrap();
        let rows = v.as_array().unwrap();
        let row = rows[0].as_array().unwrap();
        assert_eq!(row[0], Xv::Str("S%C3%A9ries".into()));
        assert_eq!(row[1], Xv::Str("/d/a&b".into()));
        assert_eq!(row[2], Xv::Int(1));
        assert_eq!(row[3], Xv::Str(String::new()));
    }

    #[test]
    fn faute_et_valeur_simple() {
        let fault = "<methodResponse><fault><value><struct><member><name>faultCode</name><value><i4>-506</i4></value></member>\
            <member><name>faultString</name><value><string>Method not defined</string></value></member></struct></value></fault></methodResponse>";
        assert_eq!(parse_response(fault), Err(XmlRpcError::Fault("Method not defined".into())));
        let s = "<methodResponse><params><param><value>0.9.8</value></param></params></methodResponse>";
        assert_eq!(parse_response(s).unwrap(), Xv::Str("0.9.8".into()));
        assert!(parse_response("<html>").is_err());
    }
}
