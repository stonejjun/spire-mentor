//! The two tiny graphs the signature tests load, built here rather than
//! committed (`*.onnx` stays out of git): the input names and shapes of a
//! FrameNet export (experiments/advisor/framenet.py), with outputs that read
//! the inputs back, so a wrong feed order shows.
//!
//! `V3`: the six frame inputs and `cand_mult`.
//!   logits = sum(cand_feats, 1), value = sum(cand_mult), aux = [0, 0],
//!   fh = cand_feats[:, :5]
//! `DC_TC`: those, then `glob_dc`, `cand_dc`, `glob_tc`, `cand_tc`.
//!   logits = sum(cand_dc, 1) + sum(cand_tc, 1),
//!   value = sum(glob_dc) + sum(glob_tc), aux = [sum(glob_dc), sum(glob_tc)],
//!   fh = cand_tc[:, :5]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use prost::Message;
use tract_onnx::pb::{
    attribute_proto::AttributeType, tensor_proto::DataType, tensor_shape_proto, type_proto,
    AttributeProto, GraphProto, ModelProto, NodeProto, OperatorSetIdProto, TensorProto,
    TensorShapeProto, TypeProto, ValueInfoProto,
};

#[derive(Clone, Copy, PartialEq)]
// The unit tests build `DcTc` alone.
#[allow(dead_code)]
pub enum Graph {
    V3,
    DcTc,
}

/// A graph written to a file of its own, removed on drop.
pub struct Fixture(PathBuf);

impl Fixture {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn write(graph: Graph) -> Fixture {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "sts2ad-signature-{}-{}.onnx",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, model(graph).encode_to_vec()).expect("write the graph");
    Fixture(path)
}

/// A dimension: a size, or the name of a dynamic axis.
enum D {
    N(i64),
    Sym(&'static str),
}

fn info(name: &str, ty: DataType, shape: &[D]) -> ValueInfoProto {
    let dim = shape
        .iter()
        .map(|d| tensor_shape_proto::Dimension {
            value: Some(match *d {
                D::N(n) => tensor_shape_proto::dimension::Value::DimValue(n),
                D::Sym(s) => tensor_shape_proto::dimension::Value::DimParam(s.into()),
            }),
            ..Default::default()
        })
        .collect();
    ValueInfoProto {
        name: name.into(),
        r#type: Some(TypeProto {
            value: Some(type_proto::Value::TensorType(type_proto::Tensor {
                elem_type: ty as i32,
                shape: Some(TensorShapeProto { dim }),
            })),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn node(op: &str, inputs: &[&str], out: &str) -> NodeProto {
    NodeProto {
        op_type: op.into(),
        name: out.into(),
        input: inputs.iter().map(|s| s.to_string()).collect(),
        output: vec![out.into()],
        ..Default::default()
    }
}

fn int_attr(mut n: NodeProto, name: &str, i: i64) -> NodeProto {
    n.attribute.push(AttributeProto {
        name: name.into(),
        r#type: AttributeType::Int as i32,
        i,
        ..Default::default()
    });
    n
}

fn longs(name: &str, v: i64) -> TensorProto {
    TensorProto {
        name: name.into(),
        data_type: DataType::Int64 as i32,
        dims: vec![1],
        int64_data: vec![v],
        ..Default::default()
    }
}

fn model(graph: Graph) -> ModelProto {
    use DataType::{Float, Int64};
    use D::{Sym, N};
    let mut input = vec![
        info("header", Int64, &[N(34)]),
        info("tok_ints", Int64, &[Sym("S"), N(5)]),
        info("tok_feats", Float, &[Sym("S"), N(22)]),
        info("tok_priv", Float, &[Sym("S"), N(2)]),
        info("cand_ints", Int64, &[Sym("C"), N(5)]),
        info("cand_feats", Float, &[Sym("C"), N(14)]),
        info("cand_mult", Float, &[Sym("C")]),
    ];
    let slice = |x: &str| node("Slice", &[x, "zero", "five", "axis1"], "fh");
    let rows = |x: &str, out: &str| int_attr(node("ReduceSum", &[x, "axis1"], out), "keepdims", 0);
    let total =
        |x: &str, out: &str, keep: i64| int_attr(node("ReduceSum", &[x], out), "keepdims", keep);
    let nodes = match graph {
        Graph::V3 => vec![
            rows("cand_feats", "logits"),
            total("cand_mult", "value", 0),
            node("Identity", &["zeros2"], "aux"),
            slice("cand_feats"),
        ],
        Graph::DcTc => {
            input.extend([
                info("glob_dc", Float, &[N(32)]),
                info("cand_dc", Float, &[Sym("C"), N(8)]),
                info("glob_tc", Float, &[N(24)]),
                info("cand_tc", Float, &[Sym("C"), N(16)]),
            ]);
            vec![
                rows("cand_dc", "dc_rows"),
                rows("cand_tc", "tc_rows"),
                node("Add", &["dc_rows", "tc_rows"], "logits"),
                total("glob_dc", "dc_sum", 1),
                total("glob_tc", "tc_sum", 1),
                int_attr(node("Concat", &["dc_sum", "tc_sum"], "aux"), "axis", 0),
                total("aux", "value", 0),
                slice("cand_tc"),
            ]
        }
    };
    ModelProto {
        ir_version: 8,
        opset_import: vec![OperatorSetIdProto {
            domain: String::new(),
            version: 17,
        }],
        graph: Some(GraphProto {
            name: "signature".into(),
            node: nodes,
            input,
            output: vec![
                info("logits", Float, &[Sym("C")]),
                info("value", Float, &[]),
                info("aux", Float, &[N(2)]),
                info("fh", Float, &[Sym("C"), N(5)]),
            ],
            initializer: vec![
                longs("axis1", 1),
                longs("zero", 0),
                longs("five", 5),
                TensorProto {
                    name: "zeros2".into(),
                    data_type: Float as i32,
                    dims: vec![2],
                    float_data: vec![0.0, 0.0],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }),
        ..Default::default()
    }
}
