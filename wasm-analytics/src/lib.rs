use serde::{Deserialize, Serialize};
use std::str::FromStr;
use wasm_bindgen::prelude::*;

const WEI_PER_NATIVE: f64 = 1_000_000_000_000_000_000.0;
const HIGH_VALUE_THRESHOLD_WEI: u128 = 1_000_000_000_000_000_000;

#[derive(Debug, Deserialize)]
struct AnalyticsInput {
    wallet_address: String,
    transactions: Vec<TransactionRecord>,
}

#[derive(Debug, Deserialize)]
struct TransactionRecord {
    #[serde(default)]
    hash: Option<String>,
    #[serde(default)]
    from_address: Option<String>,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to_address: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    value: Option<serde_json::Value>,
    #[serde(default)]
    value_formatted: Option<serde_json::Value>,
    #[serde(default)]
    gas_price: Option<serde_json::Value>,
    #[serde(default)]
    gas: Option<serde_json::Value>,
    #[serde(default)]
    gas_used: Option<serde_json::Value>,
    #[serde(default)]
    receipt_gas_used: Option<serde_json::Value>,
    #[serde(default)]
    block_timestamp: Option<String>,
}

#[derive(Debug, Serialize)]
struct AnalyticsOutput {
    total_gas_spent_wei: String,
    total_gas_spent_native: f64,
    incoming_volume_wei: String,
    incoming_volume_native: f64,
    outgoing_volume_wei: String,
    outgoing_volume_native: f64,
    total_transactions: usize,
    incoming_count: usize,
    outgoing_count: usize,
    high_value_threshold_wei: String,
    high_value_transactions: Vec<HighValueTransaction>,
}

#[derive(Debug, Serialize)]
struct HighValueTransaction {
    hash: String,
    direction: String,
    value_wei: String,
    value_native: f64,
    block_timestamp: String,
}

#[wasm_bindgen]
pub fn process_transaction_analytics(json_data: String) -> String {
    match process_transaction_analytics_inner(&json_data) {
        Ok(result) => serde_json::to_string(&result)
            .unwrap_or_else(|_| "{\"error\":\"Failed to serialize analytics\"}".to_string()),
        Err(message) => format!("{{\"error\":{}}}", serde_json::to_string(&message).unwrap()),
    }
}

fn process_transaction_analytics_inner(json_data: &str) -> Result<AnalyticsOutput, String> {
    let input: AnalyticsInput =
        serde_json::from_str(json_data).map_err(|error| format!("Invalid analytics payload: {error}"))?;
    let wallet_address = input.wallet_address.to_lowercase();

    let mut total_gas_spent_wei: u128 = 0;
    let mut incoming_volume_wei: u128 = 0;
    let mut outgoing_volume_wei: u128 = 0;
    let mut incoming_count = 0;
    let mut outgoing_count = 0;
    let mut high_value_transactions = Vec::new();

    for transaction in input.transactions {
        let from_address = transaction
            .from_address
            .or(transaction.from)
            .unwrap_or_default()
            .to_lowercase();
        let to_address = transaction
            .to_address
            .or(transaction.to)
            .unwrap_or_default()
            .to_lowercase();

        let value_wei = parse_value_as_u128(transaction.value.as_ref())
            .or_else(|| parse_formatted_value_to_wei(transaction.value_formatted.as_ref()))
            .unwrap_or(0);

        let gas_price_wei = parse_value_as_u128(transaction.gas_price.as_ref()).unwrap_or(0);
        let gas_used = parse_value_as_u128(transaction.receipt_gas_used.as_ref())
            .or_else(|| parse_value_as_u128(transaction.gas_used.as_ref()))
            .or_else(|| parse_value_as_u128(transaction.gas.as_ref()))
            .unwrap_or(0);

        total_gas_spent_wei = total_gas_spent_wei.saturating_add(gas_price_wei.saturating_mul(gas_used));

        let direction = if to_address == wallet_address {
            incoming_volume_wei = incoming_volume_wei.saturating_add(value_wei);
            incoming_count += 1;
            "incoming"
        } else if from_address == wallet_address {
            outgoing_volume_wei = outgoing_volume_wei.saturating_add(value_wei);
            outgoing_count += 1;
            "outgoing"
        } else {
            "other"
        };

        if value_wei >= HIGH_VALUE_THRESHOLD_WEI {
            high_value_transactions.push(HighValueTransaction {
                hash: transaction.hash.unwrap_or_else(|| "unknown".to_string()),
                direction: direction.to_string(),
                value_wei: value_wei.to_string(),
                value_native: wei_to_native(value_wei),
                block_timestamp: transaction
                    .block_timestamp
                    .unwrap_or_else(|| "unknown".to_string()),
            });
        }
    }

    Ok(AnalyticsOutput {
        total_gas_spent_wei: total_gas_spent_wei.to_string(),
        total_gas_spent_native: wei_to_native(total_gas_spent_wei),
        incoming_volume_wei: incoming_volume_wei.to_string(),
        incoming_volume_native: wei_to_native(incoming_volume_wei),
        outgoing_volume_wei: outgoing_volume_wei.to_string(),
        outgoing_volume_native: wei_to_native(outgoing_volume_wei),
        total_transactions: incoming_count + outgoing_count,
        incoming_count,
        outgoing_count,
        high_value_threshold_wei: HIGH_VALUE_THRESHOLD_WEI.to_string(),
        high_value_transactions,
    })
}

fn parse_value_as_u128(value: Option<&serde_json::Value>) -> Option<u128> {
    match value? {
        serde_json::Value::String(text) => u128::from_str(text).ok(),
        serde_json::Value::Number(number) => number.as_u64().map(u128::from),
        _ => None,
    }
}

fn parse_formatted_value_to_wei(value: Option<&serde_json::Value>) -> Option<u128> {
    let text = match value? {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        _ => return None,
    };

    decimal_native_to_wei(&text)
}

fn decimal_native_to_wei(text: &str) -> Option<u128> {
    let mut parts = text.trim().split('.');
    let whole = parts.next()?.parse::<u128>().ok()?;
    let fraction = parts.next().unwrap_or("0");
    let mut padded_fraction = fraction.chars().take(18).collect::<String>();

    while padded_fraction.len() < 18 {
        padded_fraction.push('0');
    }

    let fraction_value = if padded_fraction.is_empty() {
        0
    } else {
        padded_fraction.parse::<u128>().ok()?
    };

    Some(whole.saturating_mul(1_000_000_000_000_000_000u128).saturating_add(fraction_value))
}

fn wei_to_native(value: u128) -> f64 {
    value as f64 / WEI_PER_NATIVE
}
