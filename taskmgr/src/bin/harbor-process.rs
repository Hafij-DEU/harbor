//! Uses the standard pkexec authorization prompt, separate from memory tuning.
#[path = "../process.rs"]
mod process;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let action = args.next().ok_or("Missing action")?;
    let tasks = args
        .map(|s| -> Result<_, Box<dyn std::error::Error>> {
            let (pid, start) = s.split_once(':').ok_or("Invalid process reference")?;
            Ok((pid.parse::<u32>()?, start.parse::<u64>()?))
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (pid, start) in tasks {
        process::apply(pid, start, &action)?
    }
    Ok(())
}
