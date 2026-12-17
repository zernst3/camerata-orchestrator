//! Re-export of the efficiency switches, relocated to `camerata-api-types::efficiency` so the
//! server's run controls and the cockpit estimate read the same setting through one parser.

pub use camerata_api_types::efficiency::{EfficiencyConfig, EFFICIENCY_ENV};
