fn main() {
    // The sherpa-onnx and onnxruntime dylibs sit next to the helper.
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
}
