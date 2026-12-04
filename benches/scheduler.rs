//! Reproducible F5 scheduler throughput and latency benchmark.

#[path = "scheduler/environment.rs"]
mod environment;
#[path = "scheduler/measurement.rs"]
mod measurement;
#[path = "scheduler/workload.rs"]
mod workload;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    environment::print();
    measurement::run()
}
