use animation_builder::UserConfig;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let schema = schemars::generate::SchemaSettings::draft2020_12()
        .with(|settings| settings.contract = schemars::generate::Contract::Deserialize)
        .into_generator()
        .into_root_schema_for::<UserConfig>();
    println!("{}", serde_json::to_string_pretty(&schema)?);
    Ok(())
}
