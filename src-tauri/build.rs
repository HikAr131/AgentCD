fn main() {
    println!("cargo:rerun-if-changed=windows.manifest");
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows.manifest")),
    ))
    .expect("tauri build step failed");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        apply_file_description();
    }
}

/// Tauri copies the product name into FileDescription, which Explorer and Task Manager show as the
/// app's name. Swap in the approved description (PLAN decision table) and recompile the resource.
fn apply_file_description() {
    let resource =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("resource.rc");
    let content = std::fs::read_to_string(&resource).expect("generated Windows resource");
    let old = "VALUE \"FileDescription\", \"AgentCD\"";
    assert_eq!(
        content.matches(old).count(),
        1,
        "Tauri resource format changed"
    );
    std::fs::write(
        &resource,
        content.replace(old, "VALUE \"FileDescription\", \"AI 编程助手额度监控\""),
    )
    .expect("write approved file description");
    // Tauri has already emitted the link argument for this output. An empty binary
    // list recompiles the same resource.lib without emitting a duplicate argument.
    embed_resource::compile_for(&resource, &[] as &[&str], embed_resource::NONE)
        .manifest_required()
        .expect("compile approved Windows metadata");
}
