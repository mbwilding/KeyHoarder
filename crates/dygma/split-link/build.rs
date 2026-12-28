fn main() {
    println!("cargo::rustc-check-cfg=cfg(defy_matrix)");
    if matches!(keyboards::BOARD.model, "defy" | "defy-wired") && keyboards::BOARD.vendor == "dygma"
    {
        println!("cargo::rustc-cfg=defy_matrix");
    }
}
