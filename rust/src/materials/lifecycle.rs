use super::*;

#[derive(Debug)]
pub(super) enum Delta {
    Resource(Resource),
    Source(Source, u128),
    Recipe(Box<Recipe>),
    Replenish(SourceId, u64, u128),
    Loss(LotId, u64, Load),
    Delay(LotId, Instant),
    Work(Box<WorkInProgress>, Load),
    Finish(TxId, Load),
    Warehouse(WarehouseChange),
    Depart(Transit),
    Arrive(LotId),
}

impl Operation {
    pub(crate) fn s5(&self) -> bool {
        matches!(
            self,
            Self::Warehouse(_) | Self::Dispatch(_) | Self::Arrive { .. }
        ) || self.v6()
    }
    pub(crate) fn v6(&self) -> bool {
        matches!(
            self,
            Self::Warehouse(
                WarehouseChange::Nominate { .. }
                    | WarehouseChange::Succeed { .. }
                    | WarehouseChange::Relocate { .. }
            ) | Self::RegisterResource(_)
                | Self::RegisterSource(_)
                | Self::RegisterRecipe(_)
                | Self::Replenish { .. }
                | Self::DelayTransit { .. }
                | Self::TransitLoss { .. }
                | Self::BeginProduction(_)
                | Self::FinishProduction { .. }
        )
    }
}

impl Store {
    pub(super) fn prepare_warehouse(
        &self,
        tx: &Transaction,
        change: WarehouseChange,
    ) -> Result<Delta, Error> {
        match change {
            WarehouseChange::Open(c) => {
                if c.id.0 == 0 {
                    return Err(Error::InvalidId);
                }
                if c.max_mass_g == 0 || c.max_volume_ml == 0 {
                    return Err(Error::InvalidDefinition);
                }
                if self.containers.contains_key(&c.id) || self.closed_containers.contains(&c.id) {
                    return Err(Error::DuplicateDefinition);
                }
                if !tx.approvers.contains(&c.controller) {
                    return Err(Error::Unauthorized);
                }
            }
            WarehouseChange::Controller { warehouse, next } => {
                let current = self.approve(warehouse, tx)?;
                if current.controller == next {
                    return Err(Error::InvalidTransaction);
                }
                if !tx.approvers.contains(&next) {
                    return Err(Error::Unauthorized);
                }
                self.empty_warehouse(warehouse)?;
            }
            WarehouseChange::Nominate {
                warehouse,
                successor,
            } => {
                let current = self.approve(warehouse, tx)?;
                if successor
                    .is_some_and(|next| next == current.controller || !tx.approvers.contains(&next))
                {
                    return Err(Error::Unauthorized);
                }
                if self.warehouse_successor(warehouse) == successor {
                    return Err(Error::InvalidTransaction);
                }
            }
            WarehouseChange::Succeed { warehouse, former } => {
                if self.container(warehouse)?.controller != former {
                    return Err(Error::Unauthorized);
                }
                let next = self
                    .warehouse_successor(warehouse)
                    .ok_or(Error::Unauthorized)?;
                if !tx.approvers.contains(&next) {
                    return Err(Error::Unauthorized);
                }
                if self.has_backing_item(warehouse) {
                    return Err(Error::WarehouseInUse);
                }
            }
            WarehouseChange::Relocate { warehouse, place } => {
                let current = self.approve(warehouse, tx)?;
                if current.place == place {
                    return Err(Error::WrongLocation);
                }
                self.empty_warehouse(warehouse)?;
            }
            WarehouseChange::Close(warehouse) => {
                self.approve(warehouse, tx)?;
                self.empty_warehouse(warehouse)?;
            }
        }
        Ok(Delta::Warehouse(change))
    }

    fn has_backing_item(&self, site: ContainerId) -> bool {
        self.property
            .iter()
            .filter(|row| row.retired.is_none())
            .filter_map(|row| row.item)
            .any(|item| self.lot(item.lot).is_some_and(|lot| lot.container == site))
    }

    fn empty_warehouse(&self, id: ContainerId) -> Result<(), Error> {
        if self.load(id) != Some(Load::default())
            || self.work.values().any(|job| job.order.site == id)
            || self
                .transit
                .values()
                .any(|t| t.origin == id || t.cargo.container == id)
        {
            return Err(Error::WarehouseInUse);
        }
        Ok(())
    }

    pub(super) fn stage_dispatch(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        at: Instant,
        d: Dispatch,
    ) -> Result<(), Error> {
        if d.arrival <= at {
            return Err(Error::ArrivalTime);
        }
        if d.event.source == 0 || d.event.serial == 0 {
            return Err(Error::InvalidId);
        }
        let lot = self.draw(stage, d.from, d.units)?;
        let origin = self.approve(lot.container, tx)?;
        let destination = self.approve(d.to, tx)?;
        if origin.place == destination.place {
            return Err(Error::WrongLocation);
        }
        let cargo = Lot {
            id: d.cargo,
            container: d.to,
            units: d.units,
            created_at: at,
            parent: Some(lot.id),
            ..lot
        };
        // Check the lot ID using ordinary staging, then put the cargo in transit.
        self.create(stage, cargo)?;
        stage.created.remove(&cargo.id);
        let incoming = stage.incoming.remove(&d.to).ok_or(Error::Invariant)?;
        let load = self.load(d.to).ok_or(Error::Invariant)?;
        let reserved = self.incoming_load(d.to).ok_or(Error::Invariant)?;
        Self::check_capacity(destination, load.add(reserved)?.add(incoming)?)?;
        stage.extra = Some(Delta::Depart(Transit {
            cargo,
            origin: origin.id,
            arrival: d.arrival,
            event: d.event,
        }));
        Ok(())
    }

    pub(super) fn stage_arrival(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        at: Instant,
        id: LotId,
    ) -> Result<(), Error> {
        let t = self.transit(id).ok_or(Error::UnknownCargo)?;
        if at != t.arrival {
            return Err(Error::ArrivalTime);
        }
        if !tx.approvers.is_empty() {
            return Err(Error::InvalidTransaction);
        }
        // A completely lost shipment still consumes its arrival event.
        if t.cargo.units != 0 {
            stage.incoming.insert(
                t.cargo.container,
                self.physical(t.cargo.resource, t.cargo.units)?,
            );
            stage.created.insert(
                id,
                Lot {
                    created_at: at,
                    ..t.cargo
                },
            );
        }
        stage.extra = Some(Delta::Arrive(id));
        Ok(())
    }

    pub(super) fn stage_replenish(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        id: SourceId,
        units: u64,
    ) -> Result<(), Error> {
        if units == 0 {
            return Err(Error::ZeroAmount);
        }
        let (source, remaining) = self.sources.get(&id).ok_or(Error::UnknownSource)?;
        if !tx.approvers.contains(&source.controller) {
            return Err(Error::Unauthorized);
        }
        let next = remaining.checked_add(units).ok_or(Error::Overflow)?;
        if next > source.initial {
            return Err(Error::SourceCapacity);
        }
        let added = self
            .replenished_mass
            .checked_add(self.physical(source.resource, units)?.mass_g)
            .ok_or(Error::Overflow)?;
        self.initial_mass
            .checked_add(added)
            .ok_or(Error::Overflow)?;
        stage.extra = Some(Delta::Replenish(id, next, added));
        Ok(())
    }

    pub(super) fn prepare_delay(
        &self,
        tx: &Transaction,
        at: Instant,
        cargo: LotId,
        arrival: Instant,
    ) -> Result<Delta, Error> {
        let t = self.transit(cargo).ok_or(Error::UnknownCargo)?;
        if at >= t.arrival || arrival <= t.arrival {
            return Err(Error::ArrivalTime);
        }
        self.approve(t.origin, tx)?;
        self.approve(t.cargo.container, tx)?;
        Ok(Delta::Delay(cargo, arrival))
    }

    pub(super) fn stage_transit_loss(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        at: Instant,
        id: LotId,
        units: u64,
        reason: Loss,
    ) -> Result<(), Error> {
        let t = self.transit(id).ok_or(Error::UnknownCargo)?;
        if units == 0 {
            return Err(Error::ZeroAmount);
        }
        if reason == Loss::Consumed {
            return Err(Error::InvalidTransaction);
        }
        if at >= t.arrival {
            return Err(Error::ArrivalTime);
        }
        self.approve(t.origin, tx)?;
        self.approve(t.cargo.container, tx)?;
        let remaining = t
            .cargo
            .units
            .checked_sub(units)
            .ok_or(Error::InsufficientStock)?;
        let lost = self.physical(t.cargo.resource, units)?;
        stage.loss = lost.mass_g;
        stage.extra = Some(Delta::Loss(id, remaining, lost));
        Ok(())
    }

    pub(super) fn released_capacity(
        &self,
        delta: Option<&Delta>,
    ) -> Result<Option<(ContainerId, Load)>, Error> {
        Ok(match delta {
            Some(Delta::Arrive(id)) => {
                let t = self.transit(*id).ok_or(Error::Invariant)?;
                Some((
                    t.cargo.container,
                    self.physical(t.cargo.resource, t.cargo.units)?,
                ))
            }
            Some(Delta::Finish(id, load)) => {
                Some((self.work(*id).ok_or(Error::Invariant)?.order.site, *load))
            }
            _ => None,
        })
    }

    fn book(&mut self, site: ContainerId, load: Load) {
        let current = self.reserved_arrivals.entry(site).or_default();
        *current = current.add(load).expect("prepared capacity");
    }

    fn release(&mut self, site: ContainerId, load: Load) {
        if load == Load::default() {
            return;
        }
        let current = self
            .reserved_arrivals
            .get_mut(&site)
            .expect("reserved capacity");
        *current = current.sub(load).expect("prepared capacity");
        if *current == Load::default() {
            self.reserved_arrivals.remove(&site);
        }
    }

    pub(super) fn apply_lifecycle(&mut self, delta: Option<Delta>) -> bool {
        let Some(delta) = delta else {
            return false;
        };
        match delta {
            Delta::Resource(r) => {
                self.runtime_resources.insert(r.id);
                self.resources.insert(r.id, r);
            }
            Delta::Source(s, initial) => {
                self.runtime_sources.insert(s.id);
                self.sources.insert(s.id, (s, s.initial));
                self.initial_mass = initial;
            }
            Delta::Recipe(r) => {
                self.runtime_recipes.insert(r.id);
                self.recipes.insert(r.id, *r);
            }
            Delta::Replenish(id, next, mass) => {
                self.sources.get_mut(&id).expect("prepared source").1 = next;
                self.replenished_mass = mass;
            }
            Delta::Warehouse(WarehouseChange::Open(c)) => {
                self.containers.insert(c.id, (c, Load::default()));
            }
            Delta::Warehouse(WarehouseChange::Controller { warehouse, next }) => {
                self.containers
                    .get_mut(&warehouse)
                    .expect("prepared warehouse")
                    .0
                    .controller = next;
                self.successors.remove(&warehouse);
            }
            Delta::Warehouse(WarehouseChange::Nominate {
                warehouse,
                successor,
            }) => {
                if let Some(next) = successor {
                    self.successors.insert(warehouse, next);
                } else {
                    self.successors.remove(&warehouse);
                }
            }
            Delta::Warehouse(WarehouseChange::Succeed { warehouse, .. }) => {
                let next = self
                    .successors
                    .remove(&warehouse)
                    .expect("prepared nomination");
                self.containers
                    .get_mut(&warehouse)
                    .expect("prepared warehouse")
                    .0
                    .controller = next;
            }
            Delta::Warehouse(WarehouseChange::Relocate { warehouse, place }) => {
                self.containers
                    .get_mut(&warehouse)
                    .expect("prepared warehouse")
                    .0
                    .place = place;
            }
            Delta::Warehouse(WarehouseChange::Close(id)) => {
                self.containers.remove(&id);
                self.successors.remove(&id);
                self.closed_containers.insert(id);
            }
            Delta::Depart(t) => {
                let load = self
                    .physical(t.cargo.resource, t.cargo.units)
                    .expect("prepared cargo");
                self.book(t.cargo.container, load);
                assert!(self.used_lots.insert(t.cargo.id));
                assert!(self.transit.insert(t.cargo.id, t).is_none());
            }
            Delta::Delay(id, arrival) => {
                self.transit.get_mut(&id).expect("prepared cargo").arrival = arrival
            }
            Delta::Loss(id, remaining, lost) => {
                let t = self.transit.get_mut(&id).expect("prepared cargo");
                t.cargo.units = remaining;
                let site = t.cargo.container;
                self.release(site, lost);
            }
            Delta::Arrive(id) => {
                let t = self.transit.remove(&id).expect("prepared cargo");
                let physical = self
                    .physical(t.cargo.resource, t.cargo.units)
                    .expect("prepared cargo");
                self.release(t.cargo.container, physical);
                return true;
            }
            Delta::Work(job, load) => {
                self.book(job.order.site, load);
                for l in &job.output {
                    assert!(self.used_lots.insert(l.id));
                }
                assert!(self.busy.insert(job.order.worker));
                assert!(self.work.insert(job.id, *job).is_none());
            }
            Delta::Finish(id, load) => {
                let job = self.work.remove(&id).expect("prepared work");
                assert!(self.busy.remove(&job.order.worker));
                self.release(job.order.site, load);
                return true;
            }
        }
        false
    }

    pub(super) fn check_capacity(c: Container, load: Load) -> Result<(), Error> {
        if load.mass_g > c.max_mass_g || load.volume_ml > c.max_volume_ml {
            return Err(Error::Capacity);
        }
        Ok(())
    }

    pub(super) fn arrival_loads(&self) -> Result<BTreeMap<ContainerId, Load>, Error> {
        let mut loads = BTreeMap::<ContainerId, Load>::new();
        for cargo in self
            .transit
            .values()
            .map(|t| &t.cargo)
            .chain(self.work.values().flat_map(|job| &job.output))
        {
            if cargo.units == 0 {
                continue;
            }
            let load = loads.entry(cargo.container).or_default();
            *load = load.add(self.physical(cargo.resource, cargo.units)?)?;
        }
        Ok(loads)
    }

    pub(super) fn audit_transit(&self) -> Result<(), Error> {
        if self.successors.iter().any(|(&id, &next)| {
            self.container_definition(id)
                .map_or(true, |c| c.controller == next)
        }) || self.closed_containers.contains(&ContainerId(0))
            || self
                .containers
                .keys()
                .any(|id| self.closed_containers.contains(id))
        {
            return Err(Error::Invariant);
        }
        let mut events = BTreeSet::new();
        for (&id, t) in &self.transit {
            let cargo = &t.cargo;
            let source = self.container(t.origin)?;
            let target = self.container(cargo.container)?;
            let origin = match cargo.origin {
                Origin::Extracted {
                    source,
                    transaction,
                } if self.sources.contains_key(&source) => transaction,
                Origin::Crafted {
                    recipe,
                    transaction,
                } if self.recipes.contains_key(&recipe) => transaction,
                _ => return Err(Error::Invariant),
            };
            if id != cargo.id
                || id.0 == 0
                || cargo.quality > 10000
                || cargo.born_at > cargo.created_at
                || cargo.created_at > self.at
                || t.arrival <= cargo.created_at
                || t.arrival < self.at
                || source.place == target.place
                || t.event.source == 0
                || t.event.serial == 0
                || !events.insert(t.event)
                || !self.used_lots.contains(&id)
                || !self.used_tx.contains(&origin)
                || self.lots.contains_key(&id)
                || !cargo
                    .parent
                    .is_some_and(|parent| parent != id && self.used_lots.contains(&parent))
            {
                return Err(Error::Invariant);
            }
        }
        Ok(())
    }
}
