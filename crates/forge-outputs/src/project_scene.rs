//! Project the AGE AST into the subset needed by native lighting scenes.
//! Never serialize the author's source units, spans, comments or editor state.
use crate::scene3d_runtime::{Action, Field, Function, Node, Object, Scene, Unit, Value};
use crate::{scene3d_source_pairs, OutputError};
use ace_core::source::age_component::ComponentStmt;
use ace_core::source::ast::{Arg, Block, Expr, ExprKind, Item, Stmt, TypeAnn, TypeRef, TypeWord};
use ace_core::source::cst::FrontBudget;
use ace_core::source::packages::{
    project_age_package_unit_skeleton, PackageModuleInput, PACKAGES_CAPABILITY,
};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

fn word(w: TypeWord) -> String {
    match w {
        TypeWord::StrOwned => "Str".to_owned(),
        _ => format!("{w:?}").to_lowercase(),
    }
}

fn ty(t: &TypeAnn) -> Result<String> {
    match &t.kind {
        TypeRef::Record(n) => Ok(n.name.clone()),
        TypeRef::Builtin(w) => Ok(word(*w)),
        TypeRef::Inferred => Ok(String::new()),
        _ => Err("unsupported 3D helper type".into()),
    }
}

fn expr(e: &Expr) -> Result<Value> {
    let args = |args: &[Arg]| {
        args.iter()
            .map(|a| match a {
                Arg::Pos(e) => expr(e),
                _ => Err("unsupported argument in 3D expression".into()),
            })
            .collect::<Result<Vec<_>>>()
    };
    Ok(match &e.kind {
        ExprKind::IntLit(i) => Value::Int(*i),
        ExprKind::TypedLit {
            ty: TypeWord::Float,
            bits,
        } => Value::Float(f32::from_bits(*bits as u32)),
        ExprKind::StrLit(s) => Value::Text(s.clone()),
        ExprKind::BoolLit(b) => Value::Bool(*b),
        ExprKind::TypeWordArg(t) => Value::Name(word(*t)),
        ExprKind::Var(n) => Value::Name(if n.name == "self" {
            String::new()
        } else {
            n.name.clone()
        }),
        ExprKind::TupleLit(items) => Value::Vector(items.iter().map(expr).collect::<Result<_>>()?),
        ExprKind::Field { base, name } => Value::Member(Box::new(expr(base)?), name.name.clone()),
        ExprKind::Binary { lhs, op, rhs } => Value::Binary(
            op.as_str().into(),
            Box::new(expr(lhs)?),
            Box::new(expr(rhs)?),
        ),
        ExprKind::Unary { op, operand } => {
            Value::Unary(op.as_str().into(), Box::new(expr(operand)?))
        }
        ExprKind::Method {
            recv,
            name,
            args: values,
        }
        | ExprKind::MethodCall {
            recv,
            name,
            args: values,
            ..
        } => Value::Call(
            Box::new(Value::Member(Box::new(expr(recv)?), name.name.clone())),
            args(values)?,
        ),
        ExprKind::Call {
            callee,
            args: values,
        } => Value::Call(Box::new(Value::Name(callee.name.clone())), args(values)?),
        _ => {
            return Err(format!(
                "unsupported 3D expression at byte {}",
                e.span.start
            ))
        }
    })
}

fn binding(name: &str, ann: Option<&TypeAnn>, mutable: bool, value: &Expr) -> Result<Action> {
    Ok(Action::Bind(Field {
        name: name.into(),
        ty: ann.map(ty).transpose()?.unwrap_or_default(),
        mutable,
        value: expr(value)?,
    }))
}

fn block(b: &Block) -> Result<Vec<Action>> {
    b.stmts
        .iter()
        .map(|s| match s {
            Stmt::Let {
                name,
                ann,
                mutable,
                value,
                ..
            } => binding(&name.name, ann.as_ref(), *mutable, value),
            Stmt::Return { value, .. } => Ok(Action::Return(expr(value)?)),
            Stmt::Assign { target, value, .. } if target.path.is_empty() => {
                Ok(Action::Set(target.base.name.clone(), expr(value)?))
            }
            Stmt::If {
                cond, then, els, ..
            } => Ok(Action::Branch(
                expr(cond)?,
                block(then)?,
                els.as_ref().map(block).transpose()?.unwrap_or_default(),
            )),
            _ => Err("unsupported statement in 3D helper function".into()),
        })
        .collect()
}

fn handler(stmts: &[ComponentStmt]) -> Result<Vec<Action>> {
    stmts
        .iter()
        .map(|s| match s {
            ComponentStmt::Assign(a) => {
                let mut key = if a.bare {
                    a.field.clone()
                } else {
                    format!(".{}", a.field)
                };
                for member in &a.path {
                    key.push('.');
                    key.push_str(&member.name);
                }
                Ok(Action::Set(key, expr(&a.rhs)?))
            }
            ComponentStmt::AssignLocal { name, value, .. } => {
                Ok(Action::Set(name.name.clone(), expr(value)?))
            }
            ComponentStmt::Let {
                name,
                ann,
                mutable,
                value,
                ..
            } => binding(&name.name, ann.as_ref(), *mutable, value),
            ComponentStmt::Effect { value, .. } | ComponentStmt::Call { call: value, .. } => {
                Ok(Action::Invoke(expr(value)?))
            }
            ComponentStmt::If {
                cond, then, els, ..
            } => Ok(Action::Branch(
                expr(cond)?,
                handler(then)?,
                handler(els.as_deref().unwrap_or_default())?,
            )),
            _ => Err("unsupported statement in 3D message handler".into()),
        })
        .collect()
}

fn project(pairs: Vec<(String, String)>, entry: String) -> Result<Scene> {
    let inputs: Vec<_> = pairs
        .into_iter()
        .map(|(id, source)| PackageModuleInput {
            package: "app".into(),
            version: "1.0.0".into(),
            id,
            source,
            provider: None,
        })
        .collect();
    let mut scene = Scene {
        entry,
        units: Vec::new(),
        glb: BTreeMap::new(),
    };
    for input in &inputs {
        let parsed = project_age_package_unit_skeleton(
            &input.source,
            "app",
            &inputs,
            &[PACKAGES_CAPABILITY.into()],
            FrontBudget::WORK_OWNED_64MIB,
        )
        .map_err(|ds| format!("cannot project 3D scene: {ds:?}"))?;
        let mut unit = Unit {
            id: input.id.clone(),
            imports: parsed
                .imports
                .into_iter()
                .map(|i| (i.path, i.alias, i.reexport))
                .collect(),
            functions: Vec::new(),
            globals: Vec::new(),
            nodes: Vec::new(),
        };
        for item in &parsed.program.items {
            match item {
                Item::Fn(f) if !f.name.name.starts_with("__age_") => {
                    unit.functions.push(Function {
                        name: f.name.name.clone(),
                        public: parsed.exports.contains(&f.name.name),
                        params: f
                            .params
                            .iter()
                            .map(|p| Ok((p.name.name.clone(), ty(&p.ty)?)))
                            .collect::<Result<_>>()?,
                        result: ty(&f.ret)?,
                        body: block(&f.body)?,
                    });
                }
                Item::Const(c) => unit.globals.push(Field {
                    name: c.name.name.clone(),
                    ty: ty(&c.ty)?,
                    mutable: false,
                    value: expr(&c.value)?,
                }),
                Item::Store(c) => unit.globals.push(Field {
                    name: c.name.name.clone(),
                    ty: ty(&c.ty)?,
                    mutable: true,
                    value: expr(&c.value)?,
                }),
                _ => {}
            }
        }
        for (n, _, _) in &parsed.age_components {
            if n.view.exit != "view-3d" {
                continue;
            }
            let mut node = Node {
                name: n.name.name.clone(),
                public: n.public,
                params: n
                    .params
                    .iter()
                    .map(|p| (p.name.clone(), p.ty.clone()))
                    .collect(),
                messages: n
                    .messages
                    .iter()
                    .map(|m| (m.name.clone(), m.payload.clone()))
                    .collect(),
                fields: n
                    .fields
                    .iter()
                    .map(|f| {
                        Ok(Field {
                            name: f.name.clone(),
                            ty: f.ty.clone(),
                            mutable: f.mutable,
                            value: expr(&f.init)?,
                        })
                    })
                    .collect::<Result<_>>()?,
                actions: n
                    .handlers
                    .iter()
                    .map(|h| {
                        Ok((
                            h.msg.clone(),
                            h.params.iter().map(|(name, _)| name.clone()).collect(),
                            handler(&h.stmts)?,
                        ))
                    })
                    .collect::<Result<_>>()?,
                objects: Vec::new(),
            };
            for obj in &n.view.scene_components {
                if obj.parent_row.is_some() {
                    return Err("grouped 3D objects require a hierarchy descriptor".into());
                }
                node.objects.push(Object {
                    kind: obj.kind.clone(),
                    name: obj.name.clone(),
                    properties: obj
                        .attrs
                        .iter()
                        .filter(|a| a.key != "pickable")
                        .map(|a| Ok((a.key.clone(), expr(&a.value)?)))
                        .collect::<Result<_>>()?,
                });
            }
            unit.nodes.push(node);
        }
        for line in input.source.lines() {
            if let Some(args) = line
                .trim()
                .strip_prefix("//")
                .and_then(|s| s.trim().strip_prefix("@glb "))
            {
                if let Some((target, asset)) = args.trim().split_once(char::is_whitespace) {
                    scene.glb.insert(
                        target.into(),
                        asset.trim().trim_matches(['"', '\'']).replace('\\', "/"),
                    );
                }
            }
        }
        scene.units.push(unit);
    }
    if !scene
        .units
        .iter()
        .any(|u| u.id == scene.entry && !u.nodes.is_empty())
    {
        return Err("missing 3D entry node".into());
    }
    Ok(scene)
}

pub(crate) fn descriptor(
    sources: &BTreeMap<String, String>,
) -> std::result::Result<Scene, OutputError> {
    let (pairs, entry) = scene3d_source_pairs(sources);
    project(pairs, entry).map_err(|reason| OutputError::BuildFailed {
        backend: "scene3d".into(),
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene3d_runtime::DESCRIPTOR;
    use std::fs;

    const SCENE: &str = r#"use std.age_math3d.Mat4
use std.age_math3d.Vec3
fn orb_xform(i int, t float) Mat4 {
    let fi = i as float
    let pos = math3d.vec3((fi - 1.5) * 1.3, 0.35 * math3d.sin(t + fi), 0.0)
    return math3d.mat4_from_trs(pos, math3d.quat_identity(), math3d.vec3_one())
}
node Beacon {
    msg { Sunset }
    model { var sun_y float = 0.8 }
    on { .Sunset -> { .sun_y = 0.15 } }
    view-3d {
        // private author comment
        // @glb hero assets/model.glb
        primitive3d hero {
            pickable: false
            kind: "box"
            position: (-1.5, .sun_y, 0.0)
        }
        instancedMesh pillars {
            kind: "cylinder"
            transform: orb_xform
        }
    }
}
"#;

    #[test]
    fn plan046_descriptor_round_trips_typed_scene_without_project_source() {
        let sources = BTreeMap::from([("src/main.at".to_owned(), SCENE.into())]);
        let scene = descriptor(&sources).unwrap();
        assert_eq!(scene.glb["hero"], "assets/model.glb");
        let modules = scene.modules();
        let encoded = scene.encode().unwrap();
        let text = std::str::from_utf8(&encoded).unwrap();
        for forbidden in [
            "private author comment",
            "pickable",
            "view-3d {",
            "fn orb_xform",
            "@glb",
        ] {
            assert!(!text.contains(forbidden), "{forbidden}");
        }
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("scene3d")).unwrap();
        let path = dir.path().join(DESCRIPTOR);
        fs::write(&path, encoded).unwrap();
        let restored = Scene::load(dir.path(), DESCRIPTOR).unwrap().unwrap();
        assert_eq!(modules, restored.modules());
        assert!(modules[0].1.contains(".sun_y = 0.15"));
        assert!(modules[0].1.contains("transform: orb_xform"));
        let round_trip = project(modules.clone(), "main".into()).unwrap();
        assert_eq!(modules, round_trip.modules());
    }

    #[test]
    fn plan046_missing_or_corrupt_descriptor_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DESCRIPTOR);
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(dir.path().join("main.at"), SCENE).unwrap();
        assert!(Scene::load(dir.path(), "src/main.at").unwrap().is_none());
        assert!(Scene::load(dir.path(), "invalid.json").is_err());
        assert!(Scene::load(dir.path(), DESCRIPTOR).is_err());
        fs::write(&path, b"{}").unwrap();
        assert!(Scene::load(dir.path(), DESCRIPTOR).is_err());
        let sources = BTreeMap::from([("src/main.at".to_owned(), SCENE.into())]);
        let encoded = descriptor(&sources).unwrap().encode().unwrap();
        let text = std::str::from_utf8(&encoded)
            .unwrap()
            .replace("assets/model.glb", "assets/tampered.glb");
        fs::write(&path, text).unwrap();
        assert!(Scene::load(dir.path(), DESCRIPTOR)
            .err()
            .unwrap()
            .contains("digest"));
    }
}
