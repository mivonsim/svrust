// Tanggung jawab: generate header C++ (.hpp) dari HDL IR per modul.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use sv_ir::{
    datatype::{DataType, ValueKind},
    design::{Design, PortDirection, PortInfo},
    process::Statement,
};

/// Hasil codegen header C++ per modul.
#[derive(Debug, Clone)]
pub struct HppModuleOutput {
    pub nama_modul: String,
    pub kode_hpp: String,
}

/// Generator header C++ untuk satu design.
pub struct HppHeaderGenerator {
    pub versi: String,
}

impl HppHeaderGenerator {
    pub fn baru() -> Self {
        Self {
            versi: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    /// Generate header C++ untuk semua design.
    pub fn generate_all(&self, designs: &[Design]) -> Result<Vec<HppModuleOutput>, String> {
        let mut outputs = Vec::new();
        for design in designs {
            let output = self.generate_one(design)?;
            outputs.push(output);
        }
        Ok(outputs)
    }

    /// Generate header C++ untuk satu design.
    pub fn generate_one(&self, design: &Design) -> Result<HppModuleOutput, String> {
        let nama_modul = &design.name;
        let mut kode = String::new();

        // Hitung jumlah segment (split at Delay) untuk deklarasi fungsi segment.
        // Harus cocok dengan logika di codegen/cpp/src/lib.rs.
        let mut seg_count = 0;
        let mut has_stmt = false;
        for process in &design.processes {
            for stmt in &process.body {
                if matches!(stmt, Statement::Delay { .. }) {
                    if has_stmt {
                        seg_count += 1;
                        has_stmt = false;
                    }
                } else {
                    has_stmt = true;
                }
            }
            if has_stmt {
                seg_count += 1;
                has_stmt = false;
            }
        }
        if seg_count == 0 {
            seg_count = 1;
        }

        kode.push_str("#pragma once\n\n");
        kode.push_str("#include <svrust/runtime.hpp>\n");
        kode.push_str("#include <cstdint>\n");
        kode.push_str("#include <cstddef>\n");
        kode.push_str("#include <vector>\n");
        kode.push_str("#include <map>\n");
        kode.push_str("#include <functional>\n\n");
        kode.push_str("namespace svrust::generated {\n\n");
        kode.push_str(&format!("class {} {{\n", nama_modul));
        kode.push_str("public:\n");
        kode.push_str(&format!("    {}();\n", nama_modul));
        kode.push_str("    void initialize();\n");
        for i in 0..seg_count {
            kode.push_str(&format!("    int evaluate_seg{}();\n", i));
        }
        kode.push_str("    int evaluate_dispatch(int seg);\n");
        kode.push_str("    void commit();\n");
        kode.push_str("    // Automatic signal tracing for demos without $display\n");
        kode.push_str("    void dump() const;\n\n");

        // Ports
        let port_names: std::collections::HashSet<&str> = design
            .ports
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        for port in &design.ports {
            let tipe = cpp_type_from_datatype(port.data_type);
            let arah = match port.direction {
                PortDirection::Input => "input",
                PortDirection::Output => "output",
                PortDirection::Inout => "inout",
            };
            kode.push_str(&format!("    {} {};  // port {}\n", tipe, port.name, arah));
        }

        if !design.ports.is_empty() {
            kode.push('\n');
        }

        // Variables (skip jika nama sama dengan port - output logic adalah port dan variabel sekaligus)
        for var in &design.variables {
            if port_names.contains(var.name.as_str()) {
                continue;
            }
            let tipe = cpp_type_from_datatype(var.data_type);
            kode.push_str(&format!("    {} {};\n", tipe, var.name));
        }

        if !design.variables.is_empty() {
            kode.push('\n');
        }

        kode.push_str("private:\n");
        kode.push_str("    // State untuk NBA commit\n");
        kode.push_str("    std::vector<std::function<void()>> nba_updates_;\n");
        kode.push_str("    // Override tracking untuk procedural assign / deassign (LRM §14)\n");
        kode.push_str("    std::map<std::string, bool> override_active_;\n");
        kode.push_str("    // Nilai sebelumnya untuk deteksi perubahan sensitivitas (always @(sig))\n");
        kode.push_str("    std::map<std::string, std::string> prev_values_;\n");
        kode.push_str("};\n\n");
        kode.push_str("} // namespace svrust::generated\n");

        Ok(HppModuleOutput {
            nama_modul: nama_modul.clone(),
            kode_hpp: kode,
        })
    }

    /// Tulis hasil header ke berkas .hpp di direktori output.
    pub fn tulis_ke_disk(
        &self,
        outputs: &[HppModuleOutput],
        output_dir: &Path,
    ) -> Result<Vec<std::path::PathBuf>, String> {
        let include_dir = output_dir.join("include").join("modules");
        fs::create_dir_all(&include_dir)
            .map_err(|e| format!("gagal buat direktori {}: {}", include_dir.display(), e))?;

        let mut paths = Vec::new();
        for output in outputs {
            let path = include_dir.join(format!("{}.hpp", output.nama_modul));
            fs::write(&path, &output.kode_hpp)
                .map_err(|e| format!("gagal tulis {}: {}", path.display(), e))?;
            paths.push(path);
        }
        Ok(paths)
    }
}

/// C++ tipe dari DataType SystemVerilog.
pub fn cpp_type_from_datatype(dt: DataType) -> String {
    match dt.kind {
        ValueKind::Real => "double".to_string(),
        ValueKind::Supply0 => "Logic<1>".to_string(),
        ValueKind::Supply1 => "Logic<1>".to_string(),
        ValueKind::Bit | ValueKind::Logic => {
            if dt.width == 1 {
                if dt.signed {
                    "SignedBit".to_string()
                } else {
                    "Bit".to_string()
                }
            } else if dt.signed {
                format!("SignedLogic<{}>", dt.width)
            } else {
                format!("Logic<{}>", dt.width)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_ir::Design;

    #[test]
    fn generate_top_produksi_hpp() {
        let design = Design::new("top");
        let gen = HppHeaderGenerator::baru();
        let output = gen.generate_one(&design).expect("generate");
        assert!(output.kode_hpp.contains("#pragma once"));
        assert!(output.kode_hpp.contains("#include <svrust/runtime.hpp>"));
        assert!(output.kode_hpp.contains("class top"));
        assert!(output.kode_hpp.contains("int evaluate_seg0();"));
        assert!(output.kode_hpp.contains("int evaluate_dispatch(int seg);"));
        assert!(output.kode_hpp.contains("void commit();"));
    }
}
