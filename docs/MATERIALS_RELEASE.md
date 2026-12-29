# Dark World Engine 2.0 v0.6.1 — R00+.6b
28.12.2026. Candidate Rust + executable Python reference. Old Python 1.x unchanged. User requested to defer dedicated new formal tests/native compilation until computer access. Existing tests retained (not claimed newly run); both native candidate demo and Python demo included. Material Store independent of money, no cross-domain atomicity yet.
 
## Implemented
- Typed definitions for resources, fixed integer quanta and mass/volume; finite source reservoirs, explicit extraction; containers with location, controller and two independent capacity constraints.
- Lot identity, resource, amount, quality, physical age, creation time, original source or recipe provenance and parent ID for splits. Full moves also create a new child lot; zero active lots removed while IDs remain reserved.
- Explicit consumption/loss; recipe transforms exact inputs into outputs plus declared mass loss. Recipe registration rejects creation or undeclared disappearance of mass. Quality currently conservative min of input grades and recipe ceiling; not detailed production behavior.
- Atomic material batch prepare/commit, canonical TxId order, opening-stock rule, aggregate capacity, rejection of duplicate lot/tx IDs, stale/foreign basis, invalid approvals, location or quantities. No use of newly created lots until following batch. Location is static; local transfers only. 
- Journal of committed operations and derived effects, replay audit and independent mass/load reconciliation.
 
## Actual Python demonstration
Two finite sources (100 kg ore + 20 kg wood); four containers (three at same location, one remote); five resource definitions; two illustrative abstract recipes. Extract 20 kg ore, 5 kg wood. Transfer 10 kg ore and 2 kg wood into workshop. Refine 10 kg ore into 6 kg metal, 2 kg waste and 2 kg declared loss. Assemble 2 tools (3 kg) from 2 kg metal + 2 kg wood with 1 kg loss. Attempt to transfer both tools into 2 kg-capacity container (rejected), attempt remote transfer without transport (rejected), attempt excessive ore extraction (rejected). All three leave snapshot and journal intact. Move one tool into small container, destroy 1 kg waste explicitly.
 
| Final mass partition | kg |
|---|---:|
| Declared initial resource deposits | 120 |
| Remaining ore reserve | 80 |
| Remaining wood reserve | 15 |
| Active stock (all types) | 21 |
| Explicit losses (2 refine + 1 assemble + 1 destruction) | 4 |
| Sum (reserves + stock + loss) | 120 |

Active lots: 10 kg ore + 3 kg wood in first container, 4 kg metal + 1 kg waste + one 1.5 kg tool in workshop, one 1.5 kg tool in small container. Quality output 8000/10000, child moved tool retains original crafted provenance and parent=7. 6 accepted batches, 3 rejected demonstration attempts, audit OK. 
Development sanity checks (not formal suite): rejected invalid mass recipe, aggregate overspend of same lot/reserve, missing controller, draw of uncommitted output, duplicate lot, mismatched recipe, stale prepared; old state unchanged on rejection, provenance/time retained. Demo output in benchmarks/materials_demo.log. Rust source/demo not compiled.
 
## Deferred verification / remaining work
When user requests native tests: resource definitions, boundaries/overflow, duplicate/reuse, capacity by separate mass/volume, finite reserve/change, repeated draw, provenance/time, controller/location, bad recipe/quantity, stale/foreign, replay/mass/loads under randomized batches, integration invariants. No separate new test package now. Native demo command: cargo run --manifest-path rust/Cargo.toml --bin materials_demo.
Next R00+.6c reservation and combined monetary/material transaction protocol. No real manufacturing time, renewable sources, physical loss models, market or cross-region travel yet. No benchmark or full-world run in this slice.
