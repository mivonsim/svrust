// Tanggung jawab: dispatch perintah ke implementasi (C++ codegen pipeline).
use std::path::PathBuf;

use crate::cli::{Command, Options};
use crate::pipeline::compile_semua_root;
use sv_backend_clang::ClangBackend;
use sv_backend_dispatcher::BackendDispatcher;
use sv_backend_gcc::GccBackend;
use sv_backend_llvm::LlvmBackend;
use sv_cache_codegen::{CacheKey as CodegenCacheKey, CachedCodegen, SvCacheCodegen};
use sv_cache_hashing::CodegenCacheKeyComponents;
use sv_cache_semantic::{CacheKey as SemanticCacheKey, SvCacheSemantic};
use sv_codegen_cpp::CppSourceGenerator;
use sv_codegen_header::HppHeaderGenerator;
use sv_codegen_source_map::SourceMap;
use sv_config::{Backend, Profile, SvConfig};
use sv_diag::{Diagnostic, SourceId, SourceMap as DiagSourceMap};
use sv_elaborator::DesignStats;
use sv_runtime_cpp::{tulis_generated_main, tulis_runtime_headers};

pub fn dispatch(opts: Options) -> Result<(), crate::CliError> {
    let mut config = SvConfig::from_env().unwrap_or_default();
    if let Some(backend_str) = opts.backend.as_deref() {
        config = config.with_backend(Backend::from_str(backend_str).unwrap_or(Backend::default()));
    }
    if let Some(target) = opts.target {
        config = config.with_target(target);
    }
    if let Some(opt_level) = opts.opt_level {
        config = config.with_opt_level(opt_level);
    }
    if opts.release {
        config = config.with_profile(Profile::Release);
    }

    match opts.command {
        Command::Clean => {
            let _ = std::fs::remove_dir_all("container_gen");
            println!("cleaned container_gen/");
            Ok(())
        }
        Command::Help => {
            crate::cli::print_usage();
            Ok(())
        }
        Command::Version => {
            crate::cli::print_version();
            Ok(())
        }
        Command::Inspect | Command::Elaborate => {
            let (designs, _) = compile_semua_root(&opts.rtl, opts.top.as_deref(), &opts.incdir)?;
            for design in designs {
                let stats = DesignStats::of(&design);
                println!("{}", stats);
                if opts.command == Command::Elaborate {
                    println!("\nProcesses:");
                    for p in &design.processes {
                        println!(
                            "  {} ({}) - {} sensitivity",
                            p.name,
                            p.kind,
                            p.sensitivity.len()
                        );
                    }
                }
                println!();
            }
            Ok(())
        }
        Command::Codegen => {
            let (designs, sumber_hash) =
                compile_semua_root(&opts.rtl, opts.top.as_deref(), &opts.incdir)?;

            let container_gen = PathBuf::from("container_gen");
            let generated_dir = container_gen.join("generated");
            let cache_dir = container_gen.join("cache");

            // Tulis runtime headers.
            tulis_runtime_headers(&generated_dir)?;

            let mut source_map = SourceMap::baru();
            let mut codegen_cache = SvCacheCodegen::baru_dengan_root(cache_dir.clone())?;
            let semantic_cache = SvCacheSemantic::baru_dengan_root(cache_dir.clone())?;

            let cpp_gen = CppSourceGenerator::baru();
            let hpp_gen = HppHeaderGenerator::baru();

            for design in &designs {
                let nama_modul = &design.name;

                // Semantic cache key.
                let mut components = CodegenCacheKeyComponents::default();
                components.source_hash = sumber_hash.clone();
                components.target_architecture = config.target.clone();
                let kunci_semantic = SemanticCacheKey::baru(&components);

                let _cached_semantic = if config.cache_read {
                    semantic_cache.cek_semantic(&kunci_semantic)
                } else {
                    None
                };

                // Codegen cache key (content-addressed).
                let kunci_codegen = CodegenCacheKey::baru(&components);

                let (kode_cpp, kode_hpp) = if config.cache_read {
                    if let Some(cached) = codegen_cache.cek_codegen(&kunci_codegen) {
                        (cached.kode_cpp.clone(), cached.kode_hpp.clone())
                    } else {
                        let cpp_out = cpp_gen.generate_one(design)?;
                        let hpp_out = hpp_gen.generate_one(design)?;
                        codegen_cache.simpan_codegen(
                            kunci_codegen.clone(),
                            CachedCodegen {
                                nama_modul: nama_modul.clone(),
                                kode_cpp: cpp_out.kode_cpp.clone(),
                                kode_hpp: hpp_out.kode_hpp.clone(),
                                diagnistik: vec![],
                                sukses: true,
                            },
                        );
                        (cpp_out.kode_cpp, hpp_out.kode_hpp)
                    }
                } else {
                    let cpp_out = cpp_gen.generate_one(design)?;
                    let hpp_out = hpp_gen.generate_one(design)?;
                    (cpp_out.kode_cpp, hpp_out.kode_hpp)
                };

                // Tulis ke container_gen/generated/
                let cpp_path = generated_dir
                    .join("src")
                    .join(format!("{}.cpp", nama_modul));
                let hpp_path = generated_dir
                    .join("include")
                    .join("modules")
                    .join(format!("{}.hpp", nama_modul));
                std::fs::create_dir_all(cpp_path.parent().unwrap())?;
                std::fs::create_dir_all(hpp_path.parent().unwrap())?;
                std::fs::write(&cpp_path, &kode_cpp)?;
                std::fs::write(&hpp_path, &kode_hpp)?;

                // Source map entry.
                let _sv_id = source_map.daftar_source(&PathBuf::from(format!("{}.sv", nama_modul)));
                source_map.tambah_entri(sv_codegen_source_map::SourceMapEntry {
                    generated_file: cpp_path.clone(),
                    generated_line: 1,
                    generated_col: 1,
                    source_file: PathBuf::from(format!("{}.sv", nama_modul)),
                    source_line: 1,
                    source_col: 1,
                });
            }

            // Tulis generated_main.cpp untuk top module pertama.
            if let Some(design) = designs.first() {
                tulis_generated_main(&generated_dir, &design.name)?;
            }

            codegen_cache.simpan_ke_disk()?;
            semantic_cache.simpan_ke_disk()?;

            println!(
                "codegen OK: {} modul di {}",
                designs.len(),
                generated_dir.display()
            );
            Ok(())
        }
        Command::Check => {
            let (designs, _) = compile_semua_root(&opts.rtl, opts.top.as_deref(), &opts.incdir)?;
            println!(
                "check OK ({} module, top {})",
                designs.len(),
                designs
                    .iter()
                    .map(|d| d.name.as_str())
                    .collect::<Vec<_>>()
                    .join("+")
            );
            Ok(())
        }
        Command::Build | Command::Run => {
            // Gunakan compile_paths (bukan compile_semua_root) untuk menghindari
            // elaborate cache yang mengembalikan Design kosong pada cache hit.
            // compile_paths melakukan elaborasi segar tanpa cache elaborate.
            let workspace = crate::workspace::Workspace::detect()?;
            let cache_root = workspace.target_sv.join("cache");
            let mut cache = sv_cache::SvCache::baru_dengan_root(cache_root)
                .map_err(|e| crate::CliError::reported(
                    vec![sv_diag::Diagnostic::error("E0201", format!("cache gagal: {}", e), sv_diag::Span::empty(sv_diag::SourceId(0), 0))],
                    sv_diag::SourceMap::new(),
                ))?;
            let collection = crate::pipeline::collect_modules(
                &opts.rtl, &opts.incdir, None, Some(&mut cache))
                .map_err(|e| crate::CliError::reported(
                    vec![sv_diag::Diagnostic::error("E0201", e.to_string(), sv_diag::Span::empty(sv_diag::SourceId(0), 0))],
                    sv_diag::SourceMap::new(),
                ))?;
            let tops = crate::pipeline::tops_dipakai(&collection.modules, opts.top.as_deref())
                .map_err(|e| crate::CliError::reported(
                    vec![sv_diag::Diagnostic::error("E0201", e, sv_diag::Span::empty(sv_diag::SourceId(0), 0))],
                    sv_diag::SourceMap::new(),
                ))?;

            let mut designs: Vec<sv_ir::Design> = Vec::new();
            for nama_top in &tops {
                let mut design = crate::pipeline::compile_paths(
                    &opts.rtl, Some(nama_top), &opts.incdir)
                    .map_err(|e| crate::CliError::reported(
                        vec![sv_diag::Diagnostic::error("E0201", e, sv_diag::Span::empty(sv_diag::SourceId(0), 0))],
                        sv_diag::SourceMap::new(),
                    ))?;
                designs.push(design);
            }

            let container_gen = PathBuf::from("container_gen");
            let generated_dir = container_gen.join("generated");
            let cache_dir = container_gen.join("cache");
            let build_dir = container_gen.join("build");

            // Tulis runtime headers dan generated_main.
            tulis_runtime_headers(&generated_dir)?;
            if let Some(design) = designs.first() {
                tulis_generated_main(&generated_dir, &design.name)?;
            }

            // Tambahkan direktori include hasil codegen ke path compiler.
            let include_gen = generated_dir.join("include").to_string_lossy().to_string();
            if config.include_path.is_empty() {
                config.include_path = include_gen;
            } else {
                config.include_path = format!("{}:{}", include_gen, config.include_path);
            }

            // Codegen semua modul.
            let cpp_gen = CppSourceGenerator::baru();
            let hpp_gen = HppHeaderGenerator::baru();

            // Buat backend sesuai konfigurasi.
            let backend: Box<dyn sv_backend_dispatcher::Backend> = match config.backend {
                Backend::Llvm => Box::new(LlvmBackend::baru(&config)),
                Backend::Clang => Box::new(ClangBackend::baru(&config)),
                Backend::Gcc => Box::new(GccBackend::baru(&config)),
                Backend::Auto => {
                    if std::process::Command::new("sh")
                        .arg("-c")
                        .arg(format!("command -v {}", config.clang))
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false)
                    {
                        Box::new(ClangBackend::baru(&config))
                    } else if std::process::Command::new("sh")
                        .arg("-c")
                        .arg(format!("command -v {}", config.gcc))
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false)
                    {
                        Box::new(GccBackend::baru(&config))
                    } else {
                        Box::new(ClangBackend::baru(&config))
                    }
                }
            };

            let mut dispatcher = BackendDispatcher::baru(config.clone(), &cache_dir, backend)?;

            let backend_name = match config.backend {
                Backend::Llvm => "llvm",
                Backend::Clang => "clang",
                Backend::Gcc => "gcc",
                Backend::Auto => "auto",
            };

            let exe_dir = build_dir.join(backend_name).join("executable");
            let obj_dir = build_dir.join(backend_name).join("objects");
            std::fs::create_dir_all(&exe_dir)?;
            std::fs::create_dir_all(&obj_dir)?;

            for design in &designs {
                let nama_modul = &design.name;
                let cpp_path = generated_dir
                    .join("src")
                    .join(format!("{}.cpp", nama_modul));
                let executable = exe_dir.join(nama_modul);

                if !cpp_path.exists() {
                    // Generate jika belum ada.
                    let cpp_out = cpp_gen.generate_one(design)?;
                    let hpp_out = hpp_gen.generate_one(design)?;
                    std::fs::write(&cpp_path, &cpp_out.kode_cpp)?;
                    let hpp_path = generated_dir
                        .join("include")
                        .join("modules")
                        .join(format!("{}.hpp", nama_modul));
                    if let Some(parent) = hpp_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&hpp_path, &hpp_out.kode_hpp)?;
                }

                let main_cpp = generated_dir.join("src").join("generated_main.cpp");
                let artifact = dispatcher
                    .build(
                        &cpp_path,
                        &obj_dir,
                        &executable,
                        nama_modul,
                        &[main_cpp],
                    )
                    .map_err(|e| {
                        crate::CliError::reported(
                            vec![Diagnostic::error(
                                "E0301",
                                format!("build gagal untuk {}: {:?}", nama_modul, e),
                                sv_diag::Span::empty(SourceId(0), 0),
                            )],
                            DiagSourceMap::new(),
                        )
                    })?;

                println!(
                    "built {} → {} ({} bytes, {:.2}s)",
                    nama_modul,
                    artifact.object_path.display(),
                    artifact.statistik.ukuran_object_byte,
                    artifact.statistik.waktu_compilasi_detik
                );
            }

            dispatcher.simpan_cache()?;

            if opts.command == Command::Run {
                for design in &designs {
                    let executable = exe_dir.join(&design.name);
                    let mut cmd = std::process::Command::new(&executable);
                    for (nama, nilai) in &opts.plusargs {
                        cmd.arg(format!("+{nama}={nilai}"));
                    }
                    let status = cmd.status().map_err(|e| {
                        crate::CliError::reported(
                            vec![Diagnostic::error(
                                "E0302",
                                format!("gagal jalankan {}: {}", design.name, e),
                                sv_diag::Span::empty(SourceId(0), 0),
                            )],
                            DiagSourceMap::new(),
                        )
                    })?;
                    if !status.success() {
                        return Err(crate::CliError::reported(
                            vec![Diagnostic::error(
                                "E0303",
                                format!("simulasi {} gagal (exit code non-nol)", design.name),
                                sv_diag::Span::empty(SourceId(0), 0),
                            )],
                            DiagSourceMap::new(),
                        ));
                    }
                }
            } else {
                println!("build OK");
            }
            Ok(())
        }
    }
}
