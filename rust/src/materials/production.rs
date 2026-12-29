use super::*;
use lifecycle::Delta;

impl Store {
    pub(super) fn stage_work(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        at: Instant,
        order: &ProductionOrder,
    ) -> Result<(), Error> {
        if order.finish <= at {
            return Err(Error::ArrivalTime);
        }
        if order.event.source == 0 || order.event.serial == 0 {
            return Err(Error::InvalidId);
        }
        if self.worker_busy(order.worker) {
            return Err(Error::WorkerBusy);
        }
        if !tx.approvers.contains(&order.worker) {
            return Err(Error::Unauthorized);
        }
        let site = self.approve(order.site, tx)?;
        // Use the ordinary recipe checks to stage the exact opening draws and outputs.
        self.operation(
            stage,
            tx,
            at,
            &Operation::Produce {
                recipe: order.recipe,
                at: order.site,
                runs: order.runs,
                inputs: order.inputs.clone(),
                outputs: order.outputs.clone(),
            },
        )?;
        let inputs = stage
            .outgoing
            .get(&order.site)
            .copied()
            .ok_or(Error::Invariant)?;
        let output_load = stage.incoming.remove(&order.site).ok_or(Error::Invariant)?;
        let opening = self.load(order.site).ok_or(Error::Invariant)?;
        let reserved = self.incoming_load(order.site).ok_or(Error::Invariant)?;
        Self::check_capacity(site, opening.sub(inputs)?.add(reserved)?.add(output_load)?)?;
        let output = order
            .outputs
            .iter()
            .map(|id| {
                let lot = stage.created.remove(id).expect("prepared recipe output");
                Lot {
                    born_at: order.finish,
                    created_at: order.finish,
                    ..lot
                }
            })
            .collect();
        let loss_mass = std::mem::take(&mut stage.loss);
        stage.extra = Some(Delta::Work(
            Box::new(WorkInProgress {
                id: tx.id,
                order: order.clone(),
                started: at,
                input_mass: inputs.mass_g,
                output,
                loss_mass,
            }),
            output_load,
        ));
        Ok(())
    }

    pub(super) fn stage_finish(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        at: Instant,
        id: TxId,
    ) -> Result<(), Error> {
        let job = self.work(id).ok_or(Error::UnknownWork)?;
        if at != job.order.finish {
            return Err(Error::ArrivalTime);
        }
        if !tx.approvers.is_empty() {
            return Err(Error::InvalidTransaction);
        }
        let mut load = Load::default();
        for lot in &job.output {
            load = load.add(self.physical(lot.resource, lot.units)?)?;
            stage.created.insert(lot.id, *lot);
        }
        stage.incoming.insert(job.order.site, load);
        stage.loss = job.loss_mass;
        stage.extra = Some(Delta::Finish(id, load));
        Ok(())
    }

    pub(super) fn audit_work(&self) -> Result<(), Error> {
        let mut busy = BTreeSet::new();
        let mut output_ids = BTreeSet::new();
        let mut events: BTreeSet<_> = self.transit.values().map(|t| t.event).collect();
        for (&id, job) in &self.work {
            let o = &job.order;
            let recipe = self.recipes.get(&o.recipe).ok_or(Error::Invariant)?;
            if id != job.id
                || !self.used_tx.contains(&id)
                || o.runs == 0
                || job.started > self.at
                || o.finish <= job.started
                || o.finish < self.at
                || !self.containers.contains_key(&o.site)
                || !busy.insert(o.worker)
                || o.event.source == 0
                || o.event.serial == 0
                || !events.insert(o.event)
                || o.inputs.is_empty()
                || o.inputs
                    .iter()
                    .any(|d| d.units == 0 || !self.used_lots.contains(&d.lot))
                || recipe.outputs.len() != job.output.len()
                || o.outputs.len() != job.output.len()
                || self
                    .recipe_mass(&recipe.inputs)?
                    .checked_mul(o.runs as u128)
                    != Some(job.input_mass)
                || recipe.loss_mass_g.checked_mul(o.runs as u128) != Some(job.loss_mass)
            {
                return Err(Error::Invariant);
            }
            for ((q, &expected), lot) in recipe.outputs.iter().zip(&o.outputs).zip(&job.output) {
                if lot.id != expected
                    || lot.id.0 == 0
                    || !output_ids.insert(lot.id)
                    || self.lots.contains_key(&lot.id)
                    || self.transit.contains_key(&lot.id)
                    || !self.used_lots.contains(&lot.id)
                    || lot.resource != q.resource
                    || q.units.checked_mul(o.runs) != Some(lot.units)
                    || lot.container != o.site
                    || lot.quality > recipe.quality_ceiling
                    || lot.born_at != o.finish
                    || lot.created_at != o.finish
                    || lot.origin
                        != (Origin::Crafted {
                            recipe: o.recipe,
                            transaction: id,
                        })
                    || lot.parent.is_some()
                {
                    return Err(Error::Invariant);
                }
            }
        }
        if busy != self.busy {
            return Err(Error::Invariant);
        }
        Ok(())
    }
}
