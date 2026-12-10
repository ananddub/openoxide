fn main() -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: build scripts are single-threaded at this point.
    unsafe { std::env::set_var("PROTOC", protoc_bin_vendored::protoc_bin_path()?) };
    println!("cargo:rerun-if-changed=../../proto/openoxide/agent/v1/agent.proto");
    tonic_prost_build::configure().compile_protos(&["../../proto/openoxide/agent/v1/agent.proto"], &["../../proto"])?;
    Ok(())
}
