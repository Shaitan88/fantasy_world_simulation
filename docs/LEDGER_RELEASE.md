# Dark World Engine 2.0 v0.6.0 — R00+.6a
28.12.2026. Implemented the first monetary transaction slice as candidate Rust and executable Python reference. Old 1.x unchanged and old save compatibility not required. Per user request, native compilation and dedicated test package deferred until user has computer access. Existing tests are retained, not newly claimed executed in v0.6.0. No new formal test suite or native tests prepared; an equivalent native demo and Python demo are included. 

## Actual example executed (Python)
- Two independent currencies, silver and gold; five accounts with owners/controllers. Start all zero.
- Explicit issue: 1000 silver to treasury, 100 gold to merchant.
- Wage: 250 silver treasury -> worker.
- Tax: 50 silver worker -> treasury; trade payment: 100 silver worker -> merchant, same all-or-nothing batch. No material goods exchanged yet, trade is only monetary leg.
- FX trade: 40 silver worker -> merchant and 10 gold merchant -> worker, both transfers in one transaction with both approvals.
- Unfunded payment 1000 silver rejected; snapshot and journal unchanged.
- Explicit destruction of 20 silver from treasury; supply drops by exactly 20.
 
| Account | Currency | Final balance |
|---|---|---:|
| Treasury | Silver | 780 |
| Worker | Silver | 60 |
| Merchant | Silver | 140 |
| Worker | Gold | 10 |
| Merchant | Gold | 90 |
| Total currency supply (silver) | Silver | 980 |
| Total currency supply (gold) | Gold | 100 |

5 successful batches, 6 transactions, 16 balanced postings, replay audit OK. Additional development sanity checks (not formal suite): insufficient funds, circular unfunded batch, unauthorized issue/debit, direct cross-currency transfer, duplicate TxId, stale prepared commit: all rejected; no partial change; replay audit OK. Outputs in benchmarks/ledger_demo.log. No simulated full economy, native performance or new automated test suite.
 
## Implementation choices
Gross outgoing funded at start of batch (no netting with incoming within same batch). A dependency must be split into explicit ordered batches. No arbitrary winner by ID; atomic batch entirely rejected when funds insufficient; pricing and priority upstream. Issuer approval for explicit issue, controller approval for debit/destruction; owner and controller separated, no identity authentication or law enforcement yet. Monetary journal records committed batches, not denied attempts. Registry metadata immutable but registration time not journaled. Audit replays from zero and checks total currency sums; not durable storage or independent external audit.
 
## Deferred native verification matrix
When user has desktop access, prepare dedicated tests covering: registry identity/duplication; owner/controller + issuer authorization; zero/self/cross-currency/invalid leg; exact conservation per currency; atomic multi-leg FX; issuance/destruction against supply; overflow account/aggregate/revision; circular unfunded batch; duplicate IDs across batches; stale/foreign basis and prepared; canonical order independence; audit reconstruct and tampered journal detection; random batches and complete no-change rejection; future cross-domain expected-error rollback; old suites preserved. No new test package now, per explicit user preference. Native demo can later be built/run with cargo run --manifest-path rust/Cargo.toml --bin ledger_demo. 
