"""Standalone save/load demonstration. No native test claim."""
import argparse, contextlib, hashlib, io, tempfile
from pathlib import Path
from dataclasses import replace
from demo_simulation import example
import save
from entities import Kind,ANCHOR,at,Origin
from simtime import Instant,Span
import agenda as a,components as w,ledger as l,materials as m,contracts as c,property as p,simulation as s
from holds import Hold

def main(fixture_dir=None):
    with contextlib.redirect_stdout(io.StringIO()):
        baseline=example()
    counts={}
    def hook(sim):
        data=save.encode(sim);counts['mid_bytes']=len(data)
        old_basis=sim.basis();old_handle=sim.world.handle(5);old_ticket=sim.agenda.peek_due(Instant(100))
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'world.dwe'
            save.save_new(sim,path);out=save.load(path,1)
            assert path.read_bytes()==data
            try:save.save_new(sim,path)
            except FileExistsError:print('Rejected overwrite of existing snapshot')
            else:raise RuntimeError('overwrite unexpectedly accepted')
        assert save.encode(out)==data and out.basis()!=old_basis and out.world.resolve(old_handle) is None
        assert out.world.record(7).retirement is not None and out.goods.reservation(1).units==5
        assert out.contracts.obligation(2).security.observed==8 and out.agenda.pending_count()==6
        def reject(label,fn):
            before=save.encode(out)
            try:fn()
            except ValueError as exc:print('Rejected',label,':',exc)
            else:raise RuntimeError('invalid case accepted: '+label)
            assert save.encode(out)==before
        reject('foreign old basis',lambda:out.prepare(old_basis,s.EventMode(out.agenda.peek_due(Instant(100))),s.Plan(l.TxId(1,11),4,'old basis')))
        reject('foreign old ticket',lambda:out.prepare(out.basis(),s.EventMode(old_ticket),s.Plan(l.TxId(1,11),4,'old ticket')))
        reject('reused committed transaction',lambda:out.prepare(out.basis(),s.EventMode(out.agenda.peek_due(Instant(100))),s.Plan(l.TxId(1,1),4,'duplicate')))
        reject('reused bootstrap transaction',lambda:out.prepare(out.basis(),s.EventMode(out.agenda.peek_due(Instant(100))),s.Plan(l.TxId(2,1),4,'duplicate')))
        reject('wrong world',lambda:save.decode(data,99))
        reject('truncated',lambda:save.decode(data[:-1]))
        reject('trailing',lambda:save.decode(data+b'\x00'))
        bad=bytearray(data);bad[-1]^=1
        reject('payload corruption',lambda:save.decode(bad))
        bad=bytearray(data);bad[20]^=1
        reject('header world corruption',lambda:save.decode(bad))
        bad=bytearray(data);bad[8]=99
        reject('unknown version',lambda:save.decode(bad))
        # Invalid semantic record with a recomputed checksum (not a signature).
        state=save.checkpoint(out);ws=state.world._replace(next=1)
        writer=save.Writer();save.CHECKPOINT.put(writer,state._replace(world=ws))
        import struct
        prefix=struct.pack('<8sHHQQQ',save.MAGIC,save.VERSION,0,save.SCHEMA,1,len(writer.data))
        forged=prefix+struct.pack('<Q',save.checksum(prefix,writer.data))+writer.data
        reject('invalid allocator despite valid checksum',lambda:save.decode(forged))
        if fixture_dir:
            fixture_dir.mkdir(parents=True,exist_ok=True);(fixture_dir/'checkpoint_v1_mid.bin').write_bytes(data)
        print('Mid: t=4, ID 7 retired, queue=6, hold=5 kg, historical coverage=8 kg, bytes',len(data))
        return out
    # keep internal scenario output off while the hook prints its own results below
    resumed=example(checkpoint_hook=hook)
    data=save.encode(resumed);original=save.encode(baseline)
    assert data==original and save.encode(save.decode(data,1))==data
    print('Resumed equals uninterrupted bytes:',len(data),'SHA256',hashlib.sha256(data).hexdigest())
    if fixture_dir:(fixture_dir/'checkpoint_v1_final.bin').write_bytes(data)
    # A second snapshot with item/title, money hold, provenance, optional components and recurrence.
    world=w.ComponentWorld(9);province=world.spawn(Kind.PROVINCE,'March',ANCHOR)
    town=world.spawn(Kind.SETTLEMENT,'Town',at(province));actor=world.spawn(Kind.CHARACTER,'Smith',at(town))
    world.bind_origin(actor,Origin('scenario',1,Kind.CHARACTER,42))
    ap=w.AccessPlan([w.C.VITALITY,w.C.CLASSIFICATION],[w.C.VITALITY,w.C.CLASSIFICATION])
    world.commit_components(world.snapshot(ap,scope=w.Scope([actor])),[w.Mutation(actor,w.C.VITALITY,w.Vitality(15,20)),w.Mutation(actor,w.C.CLASSIFICATION,w.Classification('human:smith'))])
    money=l.Ledger(9);goods=m.Store(9);book=c.Book(9);agenda=a.Agenda()
    money.register_currency(l.Currency(1,'silver',0,actor));money.open_account(l.Account(1,1,actor,actor))
    money.execute(money.basis(),Instant(0),[l.Authorized(l.Transaction(l.TxId(2,1),l.Reason.ISSUE,'initial',(actor),(l.Issue(1,10),)),{actor})])
    money.execute(money.basis(),Instant(0),[l.Authorized(l.Transaction(l.TxId(2,2),l.Reason.OTHER,'reserve',actor,(Hold(1,1,4),)),{actor})])
    goods.register_resource(m.Resource(1,'sword',m.Unit.COUNT,'piece',1000,1000));goods.register_source(m.Source(1,1,town,actor,2,9000))
    goods.register_container(m.Container(1,town,actor,10000,10000))
    goods.execute(goods.basis(),Instant(0),[m.Transaction(l.TxId(3,1),actor,'opening',(m.Extract(1,1,1,2),),{actor})])
    goods.execute(goods.basis(),Instant(0),[m.Transaction(l.TxId(3,2),actor,'name the sword',(m.Individualize(1,2,1,'Ashblade',actor,actor),),{actor})])
    agenda.edit([a.Schedule(a.EventSpec(a.EventKey(8,1),Instant(1),0,a.EventKind.SIGNAL,actor,a.Repeat(Span(2),2)))])
    sim=s.Simulation(world,agenda,money,goods,book)
    sim.execute(sim.basis(),s.EventMode(sim.agenda.peek_due(Instant(10)),a.Disposition.CONTINUE),s.Plan(l.TxId(1,1),actor,'first recurring event'))
    second=save.encode(sim);restored=save.decode(second,9)
    assert save.encode(restored)==second and restored.agenda.pending()[0].occurrence==1
    assert restored.money.reservation(1).units==4 and restored.goods.asset(p.AssetId.item(1)).label=='Ashblade'
    assert restored.world.origin(actor).legacy_id==42
    result=restored.run_due(Instant(10),10,lambda engine,event:(a.Disposition.CONTINUE,s.Plan(l.TxId(1,event.occurrence+1),actor,'next event')))
    assert result.processed==2 and restored.agenda.pending_count()==0
    restored.audit()
    if fixture_dir:(fixture_dir/'checkpoint_v1_item.bin').write_bytes(second)
    print('Item/title, money reservation, provenance, optional components, recurring events survived; bytes',len(second))
if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--fixtures',type=Path);args=parser.parse_args();main(args.fixtures)
