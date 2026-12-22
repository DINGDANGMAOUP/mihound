//! Changes the selected member of an existing group. No retries or connection closes.
use mihound::{MihomoClient, MihomoError, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(group), Some(member)) = (args.next(), args.next()) else {
        return Err(MihomoError::config(
            "Pass GROUP MEMBER to change the selection",
        ));
    };
    let client = MihomoClient::from_env()?;
    let accepted = client.select_and_observe(&group, &member).await?;
    println!("Controller accepted {member} for {}", accepted.group);
    match accepted.observed {
        Ok(view) => println!("current={:?} fixed={:?}", view.now, view.fixed),
        Err(error) => {
            eprintln!("Refresh the group before another change. Read failed with {error}")
        }
    }
    Ok(())
}
