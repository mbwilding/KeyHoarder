use crate::Result;

pub(crate) fn verify(image: &[u8]) -> Result<()> {
    dygma_rf_gateway::verify(image).map_err(|e| format!("invalid RF API: {e:?}"))?;
    println!(
        "Matched the three RF interrupt branches, four API tables and 28 declared Thumb entry points."
    );
    Ok(())
}
