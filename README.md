# OpenCompany

Rust monorepo workspace.

## Layout

- `crates/`: shared libraries
- `apps/`: executable applications and services

## Getting started

Create a new library crate:

```bash
cargo new crates/my-lib --lib
```

Create a new binary app:

```bash
cargo new apps/my-app --bin
```

Run workspace checks from the repository root:

```bash
cargo check --workspace
```
