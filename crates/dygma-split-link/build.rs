fn main() {
    println!("cargo::rustc-check-cfg=cfg(defy_matrix)");
    if keyboards::BOARD.model == "defy" && keyboards::BOARD.vendor == "dygma" {
        println!("cargo::rustc-cfg=defy_matrix");
    }
}
