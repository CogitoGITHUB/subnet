use std::process::Command;
use std::sync::Arc;

use uom::si::electric_potential::volt;
use uom::si::energy::watt_hour;
use uom::si::power::watt;
use uom::si::thermodynamic_temperature::degree_celsius;

use crate::platform::traits::*;
use crate::units::{
    ElectricPotential, Energy, Power, ThermodynamicTemperature,
};
use crate::{Result, State, Technology};

fn field(s: &str, key: &str) -> Option<String> {
    let i = s.find(key)?;
    let rest = &s[i + key.len()..];
    let j = rest.find(58u8 as char)?;
    let line = rest[j + 1..].lines().next()?;
    let v: String = line
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric()
                || *c == 95u8 as char
                || *c == 46u8 as char
                || *c == 45u8 as char
        })
        .collect();
    if v.is_empty() { None } else { Some(v) }
}

fn read() -> Option<AndroidDevice> {
    let out = Command::new("termux-battery-status").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let percent: f32 = field(&s, "\"percentage\"")?.parse().ok()?;
    let state = match field(&s, "\"status\"").as_deref() {
        Some("CHARGING") => State::Charging,
        Some("DISCHARGING") => State::Discharging,
        Some("FULL") => State::Full,
        _ => State::Unknown,
    };
    let volts = field(&s, "\"voltage\"")
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(0.0)
        / 1000.0;
    let celsius = field(&s, "\"temperature\"")
        .and_then(|v| v.parse::<f32>().ok());
    let technology = match field(&s, "\"technology\"").as_deref() {
        Some("Li-poly") => Technology::LithiumPolymer,
        Some("Li-ion") => Technology::LithiumIon,
        _ => Technology::Unknown,
    };
    Some(AndroidDevice { percent, state, volts, celsius, technology })
}

fn missing() -> crate::Error {
    std::io::Error::from(std::io::ErrorKind::NotFound).into()
}

#[derive(Debug)]
pub struct AndroidManager;

impl BatteryManager for AndroidManager {
    type Iterator = AndroidIterator;

    fn new() -> Result<Self> {
        Ok(AndroidManager)
    }

    fn refresh(&self, battery: &mut AndroidDevice) -> Result<()> {
        match read() {
            Some(d) => {
                *battery = d;
                Ok(())
            }
            None => Err(missing()),
        }
    }
}

#[derive(Debug)]
pub struct AndroidIterator {
    device: Option<AndroidDevice>,
}

impl BatteryIterator for AndroidIterator {
    type Manager = AndroidManager;
    type Device = AndroidDevice;

    fn new(_manager: Arc<AndroidManager>) -> Result<Self> {
        Ok(AndroidIterator { device: read() })
    }
}

impl Iterator for AndroidIterator {
    type Item = Result<AndroidDevice>;

    fn next(&mut self) -> Option<Self::Item> {
        self.device.take().map(Ok)
    }
}

#[derive(Debug)]
pub struct AndroidDevice {
    percent: f32,
    state: State,
    volts: f32,
    celsius: Option<f32>,
    technology: Technology,
}

impl BatteryDevice for AndroidDevice {
    fn energy(&self) -> Energy {
        Energy::new::<watt_hour>(self.percent)
    }

    fn energy_full(&self) -> Energy {
        Energy::new::<watt_hour>(100.0)
    }

    fn energy_full_design(&self) -> Energy {
        Energy::new::<watt_hour>(100.0)
    }

    fn energy_rate(&self) -> Power {
        Power::new::<watt>(0.0)
    }

    fn state(&self) -> State {
        self.state
    }

    fn voltage(&self) -> ElectricPotential {
        ElectricPotential::new::<volt>(self.volts)
    }

    fn temperature(&self) -> Option<ThermodynamicTemperature> {
        self.celsius
            .map(ThermodynamicTemperature::new::<degree_celsius>)
    }

    fn vendor(&self) -> Option<&str> {
        None
    }

    fn model(&self) -> Option<&str> {
        None
    }

    fn serial_number(&self) -> Option<&str> {
        None
    }

    fn technology(&self) -> Technology {
        self.technology
    }

    fn cycle_count(&self) -> Option<u32> {
        None
    }
}
