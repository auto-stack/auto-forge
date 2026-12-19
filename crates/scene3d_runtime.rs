//! Data-only contract shared by the native exporters and the standalone host.
//! AGE currently verifies the compiled module against its textual input when
//! loading. Both ends lower this scene description to the same canonical input.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

pub(crate) const DESCRIPTOR: &str = "scene3d/descriptor.json";
const FORMAT: &str = "forge.scene3d/1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scene {
    pub entry: String,
    pub units: Vec<Unit>,
    pub glb: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unit {
    pub id: String,
    pub imports: Vec<(Vec<String>, Option<String>, bool)>,
    pub functions: Vec<Function>,
    pub globals: Vec<Field>,
    pub nodes: Vec<Node>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Function {
    pub name: String,
    pub public: bool,
    pub params: Vec<(String, String)>,
    pub result: String,
    pub body: Vec<Action>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Field {
    pub name: String,
    pub ty: String,
    pub mutable: bool,
    pub value: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Node {
    pub name: String,
    pub public: bool,
    pub params: Vec<(String, String)>,
    pub messages: Vec<(String, Vec<String>)>,
    pub fields: Vec<Field>,
    pub actions: Vec<(String, Vec<String>, Vec<Action>)>,
    pub objects: Vec<Object>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Object {
    pub kind: String,
    pub name: String,
    pub properties: Vec<(String, Value)>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Value {
    Int(i32),
    Float(f32),
    Bool(bool),
    Text(String),
    Name(String),
    Vector(Vec<Value>),
    Member(Box<Value>, String),
    Call(Box<Value>, Vec<Value>),
    Binary(String, Box<Value>, Box<Value>),
    Unary(String, Box<Value>),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    Set(String, Value),
    Bind(Field),
    Return(Value),
    Invoke(Value),
    Branch(Value, Vec<Action>, Vec<Action>),
}

impl Value {
    fn render(&self) -> String {
        match self {
            Self::Int(n) => n.to_string(),
            Self::Float(n) => format!("{n:?}"),
            Self::Bool(v) => v.to_string(),
            Self::Text(s) => serde_json::to_string(s).unwrap(),
            Self::Name(n) => n.clone(),
            Self::Member(base, name) => format!("{}.{name}", base.render()),
            Self::Call(callee, args) => format!("{}({})", callee.render(), values(args)),
            Self::Vector(vals) => format!("({})", values(vals)),
            Self::Binary(op, a, b) => format!("({} {op} {})", a.render(), b.render()),
            Self::Unary(op, v) => format!("{op}{}", v.render()),
        }
    }
}

fn values(items: &[Value]) -> String {
    items
        .iter()
        .map(Value::render)
        .collect::<Vec<_>>()
        .join(", ")
}

fn actions(out: &mut String, ops: &[Action]) {
    for op in ops {
        match op {
            Action::Set(target, v) => writeln!(out, "{target} = {}", v.render()).unwrap(),
            Action::Bind(f) => {
                let keyword = if f.mutable { "var" } else { "let" };
                writeln!(out, "{keyword} {} {} = {}", f.name, f.ty, f.value.render()).unwrap();
            }
            Action::Return(v) => writeln!(out, "return {}", v.render()).unwrap(),
            Action::Invoke(v) => writeln!(out, "{}", v.render()).unwrap(),
            Action::Branch(test, yes, no) => {
                writeln!(out, "if {} {{", test.render()).unwrap();
                actions(out, yes);
                if !no.is_empty() {
                    out.push_str("} else {\n");
                    actions(out, no);
                }
                out.push_str("}\n");
            }
        }
    }
}

fn visibility(public: bool) -> &'static str {
    if public {
        "pub "
    } else {
        ""
    }
}

impl Unit {
    fn render(&self) -> String {
        let mut out = String::new();
        for (path, alias, public) in &self.imports {
            let name = alias
                .as_ref()
                .map(|a| format!(" as {a}"))
                .unwrap_or_default();
            writeln!(out, "{}use {}{name}", visibility(*public), path.join(".")).unwrap();
        }
        for g in &self.globals {
            writeln!(
                out,
                "{} {}: {} = {}",
                if g.mutable { "var" } else { "const" },
                g.name,
                g.ty,
                g.value.render()
            )
            .unwrap();
        }
        for f in &self.functions {
            let params = f
                .params
                .iter()
                .map(|(n, t)| format!("{n} {t}"))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                out,
                "{}fn {}({params}) {} {{",
                visibility(f.public),
                f.name,
                f.result
            )
            .unwrap();
            actions(&mut out, &f.body);
            out.push_str("}\n");
        }
        for node in &self.nodes {
            write!(out, "{}node {}", visibility(node.public), node.name).unwrap();
            if !node.params.is_empty() {
                let params = node
                    .params
                    .iter()
                    .map(|(n, t)| format!("{n}: {t}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(out, "({params})").unwrap();
            }
            out.push_str(" {\n");
            if !node.messages.is_empty() {
                out.push_str("msg {\n");
                for (name, args) in &node.messages {
                    if args.is_empty() {
                        writeln!(out, "{name}").unwrap();
                    } else {
                        writeln!(out, "{name}({})", args.join(", ")).unwrap();
                    }
                }
                out.push_str("}\n");
            }
            if !node.fields.is_empty() {
                out.push_str("model {\n");
                for f in &node.fields {
                    writeln!(
                        out,
                        "{}{} {} = {}",
                        if f.mutable { "var " } else { "" },
                        f.name,
                        f.ty,
                        f.value.render()
                    )
                    .unwrap();
                }
                out.push_str("}\n");
            }
            if !node.actions.is_empty() {
                out.push_str("on {\n");
                for (msg, args, body) in &node.actions {
                    let params = if args.is_empty() {
                        String::new()
                    } else {
                        format!("({})", args.join(", "))
                    };
                    writeln!(out, ".{msg}{params} -> {{").unwrap();
                    actions(&mut out, body);
                    out.push_str("}\n");
                }
                out.push_str("}\n");
            }
            out.push_str("view-3d {\n");
            for obj in &node.objects {
                writeln!(out, "{} {} {{", obj.kind, obj.name).unwrap();
                for (key, val) in &obj.properties {
                    writeln!(out, "{key}: {}", val.render()).unwrap();
                }
                out.push_str("}\n");
            }
            out.push_str("}\n}\n");
        }
        out
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    digest: String,
    scene: Scene,
}

impl Scene {
    pub fn modules(&self) -> Vec<(String, String)> {
        self.units
            .iter()
            .map(|u| (u.id.clone(), u.render()))
            .collect()
    }

    #[allow(dead_code)] // Only the exporter writes the shared format.
    pub fn encode(self) -> Result<Vec<u8>, String> {
        let bytes = serde_json::to_vec(&self).map_err(|e| e.to_string())?;
        serde_json::to_vec(&Document {
            format: FORMAT.into(),
            digest: format!("{:x}", Sha256::digest(&bytes)),
            scene: self,
        })
        .map_err(|e| e.to_string())
    }

    /// Only an explicit legacy entry permits scanning the old source tree.
    /// A missing or broken descriptor must never trigger that fallback.
    pub fn load(root: &Path, entry: &str) -> Result<Option<Self>, String> {
        if entry.ends_with(".at") {
            return Ok(None);
        }
        if entry != DESCRIPTOR {
            return Err(format!("unrecognized Scene3d entry `{entry}`"));
        }
        let bytes =
            fs::read(root.join(DESCRIPTOR)).map_err(|e| format!("missing {DESCRIPTOR}: {e}"))?;
        let doc: Document =
            serde_json::from_slice(&bytes).map_err(|e| format!("invalid {DESCRIPTOR}: {e}"))?;
        if doc.format != FORMAT
            || !doc
                .scene
                .units
                .iter()
                .any(|u| u.id == doc.scene.entry && !u.nodes.is_empty())
        {
            return Err(format!("invalid {DESCRIPTOR} format or entry"));
        }
        let encoded = serde_json::to_vec(&doc.scene).map_err(|e| e.to_string())?;
        if doc.digest != format!("{:x}", Sha256::digest(encoded)) {
            return Err(format!("invalid {DESCRIPTOR} digest"));
        }
        Ok(Some(doc.scene))
    }
}
