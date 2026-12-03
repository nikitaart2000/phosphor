use crate::cards::types::CardType;
use crate::error::AppError;
use crate::pm3::{connection, emv_records};
use crate::state::{WizardMachine, WizardState};
use std::sync::Mutex;
use tauri::{AppHandle, State};

#[derive(Default)]
pub struct EmvReadState(pub tokio::sync::Mutex<()>);

#[tauri::command]
pub async fn read_emv_records(
    app: AppHandle,
    machine: State<'_, Mutex<WizardMachine>>,
    reading: State<'_, EmvReadState>,
) -> Result<emv_records::RecordDetails, AppError> {
    let _guard = reading
        .0
        .try_lock()
        .map_err(|_| AppError::CommandFailed("An EMV read is already running".into()))?;
    let (port, uid) = {
        let m = machine
            .lock()
            .map_err(|_| AppError::CommandFailed("State lock unavailable".into()))?;
        match &m.current {
            WizardState::CardIdentified {
                card_type: CardType::EMV,
                card_data,
                ..
            } => (
                m.port.clone().ok_or_else(|| AppError::DeviceNotFound)?,
                card_data.uid.clone(),
            ),
            _ => {
                return Err(AppError::InvalidTransition(
                    "Scan an EMV card before reading records".into(),
                ))
            }
        }
    };
    let raw = connection::read_emv_records_private(&app, &port).await?;
    let details =
        emv_records::parse(&raw).map_err(|message| AppError::CommandFailed(message.into()))?;
    let m = machine
        .lock()
        .map_err(|_| AppError::CommandFailed("State lock unavailable".into()))?;
    if m.port.as_deref() != Some(&port)
        || !matches!(&m.current,
        WizardState::CardIdentified { card_type: CardType::EMV, card_data, .. } if card_data.uid == uid)
    {
        return Err(AppError::InvalidTransition(
            "Scan changed during record reading; result discarded".into(),
        ));
    }
    Ok(details)
}
