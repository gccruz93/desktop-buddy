// Embute o ícone no executável (o mesmo que o `windres resources.rc` do C++).
fn main() {
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_resource::compile("resources.rc", embed_resource::NONE).manifest_optional().unwrap();
}
