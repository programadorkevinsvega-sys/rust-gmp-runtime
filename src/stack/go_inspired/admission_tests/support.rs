use std::error::Error;

use crate::stack::{GoInspiredStack, GoInspiredStackManager, StackError};

pub(super) fn allocate_go_inspired(
    manager: &GoInspiredStackManager,
    count: usize,
) -> Result<Vec<GoInspiredStack>, Box<dyn std::error::Error>> {
    let mut stacks = Vec::new();
    stacks.try_reserve_exact(count)?;
    for _ in 0..count {
        stacks.push(manager.allocate()?);
    }
    Ok(stacks)
}

