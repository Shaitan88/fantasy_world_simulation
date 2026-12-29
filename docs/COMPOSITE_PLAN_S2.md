# ADR draft S2 — composable transaction coordinator
Status: S2a–S2d are implemented in the v0.7.1 working tree. S3a records the
checked effects in the [Windows WAL](WAL_S3.md).

## Public intent contract
One world-scoped durable PlanId/TxId; actions have stable local OpId and explicit dependencies.
Use typed local handles (entity/account/lot/item/agreement/obligation), never runtime slots.
Require unique nonzero operation IDs, bounded actions/dependencies, acyclic graph; topological
order with stable OpId tiebreak. Noncommutative operations touching same object must declare
dependency or be rejected. Local handle must be declared once, kind-correct and produced by an
ancestor. No references to future output. External IDs checked against owner and WorldKey.

### Implemented contract in S2a

- `PlanId` pairs `WorldKey` and the existing `TxId`. `OpId` is a nonzero
  transaction-local `u32`. The envelope allows idle or event completion without actions.
  Authority, time, world membership of existing IDs, and revision checks use the
  existing coordinator when the envelope can be executed there.
- Validation caps the envelope at 1024 operations, 4096 dependency edges and
  4096 local input/output ports in total. Owner payload bounds and wire decode
  budgets have their own acceptance stages.
- Kahn's algorithm chooses the smallest ready `OpId`. Ancestor sets distinguish
  a real dependency path from an incidental earlier position. Repeated writes to
  the same explicit world structure or event key require a dependency path.
  Component and economic conflicts require owner footprints in S2b.
- A local address is `(PlanId, producer OpId, slot)` with a Rust type for entity,
  account, lot, item, agreement or obligation. Slots start at zero. Spawn
  declares one entity. Material creation declares lots in operation order.
  Individualization declares the backing lot followed by the item. Opening a
  contract declares the agreement followed by obligations in promise order,
  and delivery declares a lot. S5 supplies the account-creation operation.
  A watch can name a local obligation as an actual operand. Extra typed inputs
  declare graph operands for future owner staging. Validation allocates no owner IDs.
- `CompositePlan::from_legacy` gives operations stable IDs in their original
  group and input order. `ValidatedPlan::into_legacy` represents at most one
  economic bundle. The original `Simulation::execute` remains available for
  legacy plans, including plans beyond the new graph limits.
- Some adapted payloads carry runtime snapshots and leases. The envelope is an
  in-memory intent API. Canonical encoding and persistent evidence require
  normalized actions in S2c/S3.

### Implemented contract in S2b

- `Simulation::prepare_composite` validates the graph and stages its independent
  subset using the existing World, Agenda and owner preparation. The prepared
  token binds to the opening simulation revision. `execute_composite` uses that
  path plus the same exclusive commit as the original entry point. Commit validates
  all bases before applying any delta and publishes a single simulation receipt.
- Two or more economic operations keep their stable `OpId` and supplied child
  `TxId` under the parent plan. Child IDs are unique across owners and prior
  history, with one shared ID for the two legs of a paired exchange. The existing
  owner batches sort direct actions by TxId. Contract deltas are numbered by
  increasing OpId and each reads the opening state. World previews new EntityIds.
  Lots, agreements and obligations with caller-supplied IDs are staged and checked
  for collisions. A discarded or rejected preparation consumes no IDs.
- Direct activity uses at most one batch per asset owner, reusing gross opening
  funds, quantity, reservations and capacity checks. Payments, material actions
  and independent agreement commands can share one receipt. A batch of paired
  exchanges keeps the joint journal marker on both sides. Mixing paired and
  unpaired actions in the same asset batch is rejected.
- A contract settlement claims the writable money or material owner. A collateral
  observation claims an opening read of that owner. Overlap with another action's
  mutable access is rejected at owner granularity. The Book checks agreement,
  obligation and pledge conflicts. These conservative checks leave room for finer
  footprints and staged dependencies in S2c.
- The staged subset supports ordinary agenda edits along with economy and World
  changes. Explicit DAG edges, local operands and new typed watches alongside
  mixed economics await S2c. A single legacy-style contract and its watch still
  use the original path.
- The journal links the independent economic action list to owner records and
  revisions. DWE2SNAP v2 stores that list. Worlds with only legacy receipts
  continue to produce v1 bytes. S2c/S3 extend this record with normalized effects,
  dependency evidence and durable replay.

### Implemented contract in S2c

- A typed Deadline or Inspect watch can use `Reference::Local<ObligationId>`
  from an `Open` or `OpenLoan` in the same graph. The watcher declares its
  producer as its direct dependency. Slot 0 is the agreement and slots 1 onward
  are obligations in declaration order. The producer's obligation ID and due
  come from its staged command. In particular a deadline is due plus one second
  using checked arithmetic.
- The contract-to-watch edge is executable if the watcher declares just that
  dependency and has no additional local inputs. Other operations in the plan
  can use S2b's independent subset. A mixed plan requires a local edge for
  a typed watch. The legacy single-contract path still handles legacy watches.
  General staged asset writes and multiple writes to the same owner retain
  S2b's conflict checks.
- The existing agenda verifies the time and phase and the Book verifies
  permission and the promise. Preparation of both owners precedes commit.
  Journal entries store producer/watch OpIds, output slot and event key,
  sorted by watcher OpId. The agenda edit and watch record store the resolved
  effects next to that evidence. The audit checks the link against the
  contract command, scheduled event and saved watch. The existing typed
  completed-event path records overdue obligations once.
- DWE2SNAP v3 stores linked watch evidence. Histories without links keep their
  previous version. [Wire format](SAVE_V3.md)

### Accepted secured-deal path in S2d

- `Action::SecuredLoan` links an ordinary `OpenLoan` to an explicit earlier
  unpaired material operation that places the lien. Its stable child IDs
  distinguish the loan, the ledger-backed principal payment and the attachment:
  the payment shares the loan TxId and the attachment has its own TxId.
- The prepared Store record must show an active asset owned by the borrower
  and encumbered in favor of the creditor. The second contract delta attaches
  it to the newly opened obligation and uses the same approval checks as a
  standalone attachment. The direct goods batch can transfer the title of a
  separate asset and move physical goods. Title transfer does not move custody.
- The same obligation output can produce a deadline watch. Agenda preflight for
  this package runs after the other owner deltas. Reusing the current event key
  rejects the plan and leaves every prepared ID available for retry. Funds still
  come from opening ledger balances. The coordinator commits once.
- DWE2SNAP v4 adds the scoped lien dependency. Historical Store replay verifies
  ownership and lien against the specific prepared material batch, and contract
  replay checks both the loan and the attachment. Existing v1–v3 layouts are
  preserved. [Wire format](SAVE_V4.md)

## Prepare and commit
1. Freeze opening owner revisions, immutable authorization context, simulation time/cause and content version.
2. Resolve local IDs deterministically using staged owner ID allocation; rejected plans do not consume them.
3. Validate each action on a touched-state overlay: world/agenda/components, ledger, material, titles, contracts.
   Overlay stores opening values plus staged changes; no full world deepcopy.
4. Funding default: gross outgoing balance against opening unreserved funds; incoming money and released holds
   cannot fund unrelated operations in the same plan. Explicit dependent funding from a real incoming transfer
   is a later policy, never automatic credit. Existing behavior must remain identical through adapter.
5. For each action validate auth, lifecycle, time, cause, capacity, reservations, debt and references; inspect
   opening and staged state as explicitly declared. Produce normalized effects + read versions + approvals.
6. Cross-check all owner changes, money/mass/ownership conservation and event order.
7. Acquire exclusive coordinator commit; validate revisions, then apply prepared changes only; one
   global receipt, stable per-action evidence and owner journal links. No callbacks or expected-error
   branches after first mutation. Crash recovery and durable publication are S3, not implied by S2.

## Evidence and IDs
Keep plan ID separate from child action identity: (plan ID, OpId, effect ordinal).
Specify canonical serialization/order and precise per-owner/cross-domain links for S3 WAL.
Record actor, effective authorization, referenced opening/staged values, action kind, cause, effects
and resulting revisions. No ephemeral handles, wall time or thread completion order.

## First implementation slices
- S2a action envelope + DAG/ref validation, adapter to the legacy coordinator.
- S2b owner touched-state overlays, mixed independent money/material/contract actions, staged allocations.
- S2c executable contract-to-agenda dependency with local obligation resolution, cross-link evidence and codec.
- S2d mixed scenario, adversarial acceptance, measure memory/latency; gate before WAL.
Do not declare dynamic registration, new property rights or economic policy done merely because envelope exists.

## Required tests
Duplicate/cycle/unknown/foreign local ref; stale opening revision; late invalid action leaves
all owner bytes and queue state unchanged; no duplicate TxId or IDs burned; money and mass
conservation; claim/release and gross spending restrictions; loan+title+appointment+deadline;
invalid authority on a later action; deterministic replay evidence/order across task input ordering;
legacy single-operation fixtures and all current tests pass. No shared mutable owner in workers.
