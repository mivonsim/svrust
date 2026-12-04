// Tanggung jawab: integration tests untuk pipeline C++ codegen SVRust.
use std::sync::Arc;
use sv_cache_codegen::{CacheKey as CodegenCacheKey, CachedCodegen, SvCacheCodegen};
use sv_cache_hashing::CodegenCacheKeyComponents;
use sv_codegen_cpp::{dependency_resolver::bangun_graf_dari_outputs, CppSourceGenerator};
use sv_ir::{
    datatype::{DataType, ValueKind},
    design::{Design, PortDirection, PortInfo},
    expr::{BinOp, Expr},
    process::{AssignStyle, Process, ProcessKind, Statement},
    variable::{VarDecl, VarKind},
};

/// Helper: buat design test sederhana.
fn buat_design_top() -> Design {
    let mut design = Design::new("top");
    design.ports.push(PortInfo {
        name: "clk".to_string(),
        direction: PortDirection::Input,
        data_type: DataType::bit(),
    });
    design.ports.push(PortInfo {
        name: "y".to_string(),
        direction: PortDirection::Output,
        data_type: DataType::logic(8),
    });
    design.variables.push(Arc::new(VarDecl::new(
        "temp",
        sv_ir::scope::ScopePath::root(),
        DataType::logic(8),
        VarKind::Variable,
        1,
    )));
    design
}

/// Helper: buat design dengan process dan assignment.
fn buat_design_dengan_proses() -> Design {
    let mut design = Design::new("top");
    design.variables.push(Arc::new(VarDecl::new(
        "a",
        sv_ir::scope::ScopePath::root(),
        DataType::logic(8),
        VarKind::Variable,
        0,
    )));
    design.variables.push(Arc::new(VarDecl::new(
        "b",
        sv_ir::scope::ScopePath::root(),
        DataType::logic(8),
        VarKind::Variable,
        1,
    )));
    design.variables.push(Arc::new(VarDecl::new(
        "y",
        sv_ir::scope::ScopePath::root(),
        DataType::logic(8),
        VarKind::Variable,
        2,
    )));
    design.processes.push(Process {
        name: "proc1".to_string(),
        kind: ProcessKind::Combinational,
        sensitivity: vec![],
        level_sensitive: false,
        body: vec![Statement::Assign {
            assignment: sv_ir::process::Assignment {
                target: 2,
                slice: None,
                part_dinamis: None,
                extra_slices: vec![],
                value: Expr::Bin {
                    op: BinOp::BitAnd,
                    lhs: Box::new(Expr::SignalRef {
                        signal: 0,
                        data_type: DataType::logic(8),
                    }),
                    rhs: Box::new(Expr::SignalRef {
                        signal: 1,
                        data_type: DataType::logic(8),
                    }),
                    data_type: DataType::logic(8),
                },
                style: AssignStyle::Blocking,
            },
            span: sv_ir::process::Span::default(),
        }],
        span: sv_ir::process::Span::default(),
    });
    design
}

#[test]
fn codegen_produksi_cpp_dengan_port_dan_variabel() {
    let design = buat_design_top();
    let gen = CppSourceGenerator::baru();
    let output = gen.generate_one(&design).expect("generate");

    // Harus mengandung class definition
    assert!(output.kode_cpp.contains("void svrust::generated::top::initialize()"));
    assert!(output.kode_cpp.contains("int svrust::generated::top::evaluate_seg0()"));
    assert!(output.kode_cpp.contains("void svrust::generated::top::commit()"));

    // Header berisi class definition dan variable declarations.
    let hpp_gen = sv_codegen_header::HppHeaderGenerator::baru();
    let hpp_output = hpp_gen.generate_one(&design).expect("generate");
    assert!(hpp_output.kode_hpp.contains("class top"));
    assert!(hpp_output.kode_hpp.contains("Bit clk;"));
    assert!(hpp_output.kode_hpp.contains("Logic<8> y;"));
    assert!(hpp_output.kode_hpp.contains("Logic<8> temp;"));

    // Harus include runtime
    assert!(output.kode_cpp.contains("#include <svrust/runtime.hpp>"));
}

#[test]
fn codegen_produksi_cpp_dengan_proses_dan_assignment() {
    let design = buat_design_dengan_proses();
    let gen = CppSourceGenerator::baru();
    let output = gen.generate_one(&design).expect("generate");

    // Harus mengandung assignment dari IR
    assert!(output.kode_cpp.contains("a & b"));
    assert!(output.kode_cpp.contains("y ="));
}

#[test]
fn dependency_resolver_topological_sort() {
    let design1 = buat_design_top();
    let gen = CppSourceGenerator::baru();
    let out1 = gen.generate_one(&design1).expect("generate");

    let design2 = Design::new("sub");
    let out2 = gen.generate_one(&design2).expect("generate");

    // top dependensi pada sub (simulasi)
    let mut out1_mod = out1.clone();
    out1_mod.dependensi = vec!["sub".to_string()];

    let outputs = vec![out1_mod, out2];
    let graf = bangun_graf_dari_outputs(&outputs);

    assert!(!graf.has_siklus);

    // sub harus sebelum top
    let sub_idx = graf.urutan_build.iter().position(|n| n == "sub").unwrap();
    let top_idx = graf.urutan_build.iter().position(|n| n == "top").unwrap();
    assert!(sub_idx < top_idx);
}

#[test]
fn cache_codegen_content_addressed() {
    let mut cache = SvCacheCodegen::baru();
    let mut components = CodegenCacheKeyComponents::default();
    components.source_hash = "hash_sama".to_string();
    let kunci1 = CodegenCacheKey::baru(&components);

    components.source_hash = "hash_beda".to_string();
    let kunci2 = CodegenCacheKey::baru(&components);

    assert_ne!(kunci1, kunci2, "sumber berbeda harus kunci berbeda");

    // Simpan dan cek
    cache.simpan_codegen(
        kunci1.clone(),
        CachedCodegen {
            nama_modul: "top".to_string(),
            kode_cpp: "// cpp".to_string(),
            kode_hpp: "// hpp".to_string(),
            diagnistik: vec![],
            sukses: true,
        },
    );
    assert!(cache.cek_codegen(&kunci1).is_some());
    assert!(cache.cek_codegen(&kunci2).is_none());
}

#[test]
fn tipe_cpp_dari_datatype() {
    use sv_codegen_cpp::cpp_type_from_datatype;

    assert_eq!(cpp_type_from_datatype(DataType::bit()), "Bit");
    assert_eq!(cpp_type_from_datatype(DataType::logic(1)), "Bit");
    assert_eq!(cpp_type_from_datatype(DataType::logic(32)), "Logic<32>");
    assert_eq!(
        cpp_type_from_datatype(DataType::signed(32)),
        "SignedLogic<32>"
    );
    assert_eq!(cpp_type_from_datatype(DataType::real()), "double");
    assert_eq!(
        cpp_type_from_datatype(DataType {
            kind: ValueKind::Logic,
            width: 4,
            signed: false,
            net_resolution: Default::default(),
        }),
        "Logic<4>"
    );
}
