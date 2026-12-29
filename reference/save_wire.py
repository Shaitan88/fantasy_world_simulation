"""Explicit Python adapter for version 1 Rust wire schema. No pickle/eval or dynamic imports."""
from collections import namedtuple
import struct
import entities as e, components as w, agenda as a, ledger as l, materials as m, property as p, contracts as c, simulation as s, holds as h
from simtime import Instant,Span
MAX_PAYLOAD=256*1024*1024
MAX_ITEMS=1_000_000
MAX_STRING=1024*1024
class SaveError(ValueError):pass
class Writer:
    def __init__(self):self.data=bytearray()
    def raw(self,b):
        if len(self.data)+len(b)>MAX_PAYLOAD:raise SaveError('size')
        self.data.extend(b)
class Reader:
    def __init__(self,b):self.data=memoryview(b);self.pos=0
    def raw(self,n):
        end=self.pos+n
        if n<0 or end>len(self.data):raise SaveError('truncated')
        out=self.data[self.pos:end];self.pos=end;return out
    def done(self):return self.pos==len(self.data)
class Codec:
    def __init__(self,put,get):self.put=put;self.get=get
def number(n):
    def put(w,v):
        if type(v) is not int or not 0<=v<1<<(8*n):raise SaveError('integer range')
        w.raw(v.to_bytes(n,'little'))
    return Codec(put,lambda r:int.from_bytes(r.raw(n),'little'))
U8,U16,U32,U64,U128=(number(n) for n in (1,2,4,8,16))
def checked_count(v,limit):
    if v>limit:raise SaveError('size')
    return v
def boolean_put(w,v):
    if type(v) is not bool:raise SaveError('boolean')
    U8.put(w,int(v))
def boolean_get(r):
    n=U8.get(r)
    if n not in (0,1):raise SaveError('boolean')
    return bool(n)
BOOL=Codec(boolean_put,boolean_get)
def string_put(w,v):
    if type(v) is not str:raise SaveError('string')
    b=v.encode('utf-8');U32.put(w,checked_count(len(b),MAX_STRING));w.raw(b)
def string_get(r):return bytes(r.raw(checked_count(U32.get(r),MAX_STRING))).decode('utf-8')
STR=Codec(string_put,string_get)
def id_get(r):
    n=U64.get(r)
    if n==0:raise SaveError('zero entity id')
    return n
def id_put(w,n):
    if n==0:raise SaveError('zero entity id')
    U64.put(w,n)
ID=Codec(id_put,id_get)
def opt(d):
    def put(w,v):
        BOOL.put(w,v is not None)
        if v is not None:d.put(w,v)
    return Codec(put,lambda r:d.get(r) if BOOL.get(r) else None)
def vec(d):
    def put(w,v):
        U32.put(w,checked_count(len(v),MAX_ITEMS))
        for x in v:d.put(w,x)
    return Codec(put,lambda r:tuple(d.get(r) for _ in range(checked_count(U32.get(r),MAX_ITEMS))))
def tup(*ds):
    def put(w,v):
        if len(v)!=len(ds):raise SaveError('tuple arity')
        for d,x in zip(ds,v):d.put(w,x)
    return Codec(put,lambda r:tuple(d.get(r) for d in ds))
def ordered(d,key,convert):
    seq=vec(d)
    def put(w,v):
        vals=tuple(sorted(v,key=key))
        seq.put(w,vals)
    def get(r):
        vals=seq.get(r)
        if any(key(x)>=key(y) for x,y in zip(vals,vals[1:])):raise SaveError('noncanonical ordering')
        return convert(vals)
    return Codec(put,get)
def setof(d):return ordered(d,lambda x:x,frozenset)
def pairs(k,v):return ordered(tup(k,v),lambda x:x[0],tuple)
def rec(cls,**fields):
    # Explicit field order is wire order, NOT necessarily dataclass constructor order.
    def put(w,v):
        if type(v) is not cls:raise SaveError('record type')
        for name,d in fields.items():d.put(w,getattr(v,name))
    return Codec(put,lambda r:cls(**{name:d.get(r) for name,d in fields.items()}))
def variants(*rows):
    def put(w,v):
        for tag,(cls,d) in enumerate(rows,1):
            if type(v) is cls:
                U8.put(w,tag)
                if d is not None:d.put(w,v)
                return
        raise SaveError('unknown variant')
    def get(r):
        tag=U8.get(r)
        if not 1<=tag<=len(rows):raise SaveError('unknown variant')
        _,d=rows[tag-1]
        return d.get(r) if d is not None else None
    return Codec(put,get)
def enum(*values):
    def put(w,v):
        for n,x in enumerate(values,1):
            if type(x) is type(v) and x==v:U8.put(w,n);return
        raise SaveError('enum')
    def get(r):
        n=U8.get(r)
        if not 1<=n<=len(values):raise SaveError('enum')
        return values[n-1]
    return Codec(put,get)
def custom(base,to,back):return Codec(lambda w,v:base.put(w,to(v)),lambda r:back(base.get(r)))

TIME=rec(Instant,seconds=U64);SPAN=rec(Span,seconds=U64)
KIND=enum(e.Kind.PROVINCE,e.Kind.SETTLEMENT,e.Kind.CHARACTER,e.Kind.HOUSEHOLD,e.Kind.COHORT,e.Kind.POLITY,e.Kind.ORGANIZATION,e.Kind.ENTERPRISE,e.Kind.ARMY,e.Kind.ITEM,e.Kind.CREATURE)
def presence_put(w,v):
    tag={'anchor':1,'at':2,'unknown':3,'nonspatial':4}.get(v.mode)
    if tag is None:raise SaveError('presence')
    U8.put(w,tag)
    if tag==2:ID.put(w,v.target)
def presence_get(r):
    tag=U8.get(r)
    if tag==1:return e.ANCHOR
    if tag==2:return e.at(ID.get(r))
    if tag==3:return e.UNKNOWN
    if tag==4:return e.NONSPATIAL
    raise SaveError('presence')
PRES=Codec(presence_put,presence_get)
RET=rec(e.Retirement,at=TIME,reason=STR)
ORIGIN=rec(e.Origin,source=STR,schema=U32,kind=KIND,legacy_id=U64)
VITAL=rec(w.Vitality,current=U64,maximum=U64)
DUR=rec(w.Durability,basis_points=U16)
CLASS=rec(w.Classification,definition=STR)
COMP=enum(w.C.PRESENCE,w.C.LEGACY_ORIGIN,w.C.VITALITY,w.C.DURABILITY,w.C.CLASSIFICATION)
VALUE=variants((e.Presence,PRES),(e.Origin,ORIGIN),(w.Vitality,VITAL),(w.Durability,DUR),(w.Classification,CLASS))
def mut_put(out,x):
    ID.put(out,x.entity)
    if x.value is None:U8.put(out,2);COMP.put(out,x.component)
    else:
        if type(x.value) is not {w.C.PRESENCE:e.Presence,w.C.LEGACY_ORIGIN:e.Origin,**w.TYPES}.get(x.component):raise SaveError('mutation type')
        U8.put(out,1);VALUE.put(out,x.value)
def mut_get(r):
    id=ID.get(r);tag=U8.get(r)
    if tag==2:return w.Mutation(id,COMP.get(r))
    if tag==1:
        v=VALUE.get(r);component={e.Presence:w.C.PRESENCE,e.Origin:w.C.LEGACY_ORIGIN,w.Vitality:w.C.VITALITY,w.Durability:w.C.DURABILITY,w.Classification:w.C.CLASSIFICATION}[type(v)]
        return w.Mutation(id,component,v)
    raise SaveError('mutation tag')
MUT=Codec(mut_put,mut_get)
STRUCT=variants((w.Spawn,rec(w.Spawn,key=U64,kind=KIND,name=STR,presence=PRES)),(w.Relocate,rec(w.Relocate,entity=ID,presence=PRES)),(w.Retire,rec(w.Retire,entity=ID,reason=STR)))
KEY=rec(a.EventKey,source=U64,serial=U64)
EVENTK=enum(*a.EventKind)
REPEAT=rec(a.Repeat,every=SPAN,remaining=opt(U64))
SPEC=rec(a.EventSpec,key=KEY,at=TIME,phase=U16,kind=EVENTK,subject=opt(ID),repeat=opt(REPEAT))
EVENT=rec(a.Event,spec=SPEC,occurrence=U64)
EDIT=variants((a.Schedule,rec(a.Schedule,spec=SPEC)),(a.Cancel,rec(a.Cancel,key=KEY)),(a.Reschedule,rec(a.Reschedule,key=KEY,at=TIME,phase=U16)))
DISP=enum(a.Disposition.CONTINUE,a.Disposition.STOP)

TXID=rec(l.TxId,source=U64,serial=U64)
CURRENCY=rec(l.Currency,id=U64,code=STR,decimals=U8,issuer=ID)
ACCOUNT=rec(l.Account,id=U64,currency=U64,owner=ID,controller=ID)
REASON=enum(*l.Reason)
HOLD=rec(h.Hold,target=U64,id=U64,amount=U64)
REL=rec(h.Release,id=U64,amount=U64);CLAIM=rec(h.Claim,id=U64,amount=U64)
LEG=variants((l.Transfer,rec(l.Transfer,source=U64,target=U64,amount=U64)),(l.Issue,rec(l.Issue,target=U64,amount=U64)),(l.Destroy,rec(l.Destroy,source=U64,amount=U64)),(h.Hold,HOLD),(h.Release,REL),(h.Claim,CLAIM))
LTX=rec(l.Transaction,id=TXID,reason=REASON,memo=STR,actor=ID,legs=vec(LEG))
AUTH=rec(l.Authorized,tx=LTX,approvers=setof(ID))
ENDPOINT=enum('account','circulation');SIDE=enum(l.Side.DEBIT,l.Side.CREDIT)
POSTING=rec(l.Posting,currency=U64,endpoint=ENDPOINT,id=U64,side=SIDE,amount=U64)
JTX=rec(l.JournalTransaction,authorization=AUTH,postings=vec(POSTING))
LJ=rec(l.JournalBatch,revision=U64,at=TIME,joint=BOOL,contract=BOOL,entries=vec(JTX))

UNIT=enum(m.Unit.COUNT,m.Unit.MASS,m.Unit.VOLUME);LOSS=enum(m.Loss.CONSUMED,m.Loss.DECAY,m.Loss.DESTROYED,m.Loss.SPILLED)
RESOURCE=rec(m.Resource,id=U64,key=STR,unit=UNIT,quantum=STR,mass_g=U64,volume_ml=U64)
CONTAINER=rec(m.Container,id=U64,place=ID,controller=ID,max_mass_g=U128,max_volume_ml=U128)
SOURCE=rec(m.Source,id=U64,resource=U64,place=ID,controller=ID,initial=U64,quality=U16)
QUANT=rec(m.Quantity,resource=U64,units=U64)
RECIPE=rec(m.Recipe,id=U64,key=STR,inputs=vec(QUANT),outputs=vec(QUANT),loss_mass_g=U128,quality_ceiling=U16)
MORIGIN=rec(m.Origin,type=enum('source','recipe'),id=U64,transaction=TXID)
LOT=rec(m.Lot,id=U64,resource=U64,container=U64,units=U64,quality=U16,born_at=TIME,created_at=TIME,origin=MORIGIN,parent=opt(U64))
DRAW=rec(m.Draw,lot=U64,units=U64)
BROKEN=rec(m.BrokenHold,id=U64,units=U64)
ASSET=rec(p.AssetId,kind=enum(0,1),id=U64)
AK=enum(p.AssetKind.ITEM,p.AssetKind.LAND,p.AssetKind.BUILDING,p.AssetKind.ENTERPRISE,p.AssetKind.OTHER)
PROPERTY=variants((p.Register,rec(p.Register,entity=ID,kind=AK,label=STR,owner=ID,holder=ID)),(p.Transfer,rec(p.Transfer,asset=ASSET,to=ID)),(p.ChangeHolder,rec(p.ChangeHolder,asset=ASSET,to=ID)),(p.GrantUse,rec(p.GrantUse,asset=ASSET,user=ID)),(p.RevokeUse,rec(p.RevokeUse,asset=ASSET)),(p.PlaceLien,rec(p.PlaceLien,asset=ASSET,creditor=ID)),(p.ReleaseLien,rec(p.ReleaseLien,asset=ASSET)),(p.Wear,rec(p.Wear,item=U64,amount=U16)))
OP=variants((m.Extract,rec(m.Extract,source=U64,to=U64,new_lot=U64,units=U64)),(m.Move,rec(m.Move,source=U64,to=U64,new_lot=U64,units=U64)),(m.Consume,rec(m.Consume,source=U64,units=U64,reason=LOSS)),(h.Hold,HOLD),(h.Release,REL),(h.Claim,CLAIM),(m.Individualize,rec(m.Individualize,source=U64,new_lot=U64,item=U64,label=STR,owner=ID,maker=opt(ID))),(m.MoveItem,rec(m.MoveItem,item=U64,to=U64,new_lot=U64,new_owner=opt(ID))),(m.DestroyItem,rec(m.DestroyItem,item=U64,reason=LOSS)),(m.ForcedLoss,rec(m.ForcedLoss,source=U64,units=U64,reason=LOSS,broken=vec(BROKEN))),(m.Property,rec(m.Property,action=PROPERTY)),(m.Produce,rec(m.Produce,recipe=U64,container=U64,runs=U64,inputs=vec(DRAW),outputs=vec(U64))))
MTX=rec(m.Transaction,id=TXID,actor=ID,memo=STR,operations=vec(OP),approvers=setof(ID))
MJ=rec(m.JournalBatch,revision=U64,at=TIME,joint=BOOL,contract=BOOL,transactions=vec(MTX),draws=pairs(U64,U64),extraction=pairs(U64,U64),created=vec(LOT),loss_mass_g=U128)

TERMS=variants((c.MoneyTerms,rec(c.MoneyTerms,currency=U64)),(c.GoodsTerms,rec(c.GoodsTerms,resource=U64,min_quality=U16)))
AGREEMENT=rec(c.Agreement,id=U64,a=ID,b=ID,label=STR)
PROMISE=rec(c.Promise,id=U64,debtor=ID,creditor=ID,terms=TERMS,amount=U64,due=TIME)
SEC=variants((c.MoneyHold,rec(c.MoneyHold,id=U64)),(c.GoodsHold,rec(c.GoodsHold,id=U64)),(c.Lien,rec(c.Lien,asset=ASSET)))
ACTION=variants((c.Open,rec(c.Open,agreement=AGREEMENT,promises=vec(PROMISE))),(c.OpenLoan,rec(c.OpenLoan,agreement=AGREEMENT,promise=PROMISE,source=U64,target=U64,principal=U64)),(c.Pay,rec(c.Pay,obligation=U64,source=U64,target=U64,amount=U64,hold=opt(U64))),(c.Deliver,rec(c.Deliver,obligation=U64,source=U64,to=U64,new_lot=U64,units=U64,hold=opt(U64))),(c.ObserveDeadline,rec(c.ObserveDeadline,obligation=U64)),(c.Reschedule,rec(c.Reschedule,obligation=U64,due=TIME)),(c.Waive,rec(c.Waive,obligation=U64,amount=U64)),(c.SetUncollectible,rec(c.SetUncollectible,obligation=U64,value=BOOL)),(c.Attach,rec(c.Attach,obligation=U64,key=SEC)),(c.Inspect,rec(c.Inspect,obligation=U64)),(c.Detach,rec(c.Detach,obligation=U64)))
COMMAND=rec(c.Command,id=TXID,actor=ID,memo=STR,approvers=setof(ID),action=ACTION)
EVIDENCE=rec(c.Evidence,domain=enum('money','goods'),revision=U64)
CJ=rec(c.Entry,revision=U64,at=TIME,command=COMMAND,evidence=opt(EVIDENCE),observed=opt(U64),money_basis_revision=U64,goods_basis_revision=U64)
REVISIONS=rec(s.Revisions,world=U64,agenda=U64,money=U64,goods=U64,contracts=U64)
CAUSE=variants((s.EventCause,rec(s.EventCause,event=EVENT,disposition=DISP)),(type(None),None))
WATCH=variants((s.DeadlineWatch,rec(s.DeadlineWatch,obligation=U64,due=TIME)),(s.InspectWatch,rec(s.InspectWatch,obligation=U64)))
ECONOMY=variants((type(None),None),(s.Direct,rec(s.Direct,money=opt(AUTH),goods=opt(MTX))),(c.Command,COMMAND))
RECEIPT=rec(s.Receipt,revision=U64,at=TIME,id=TXID,cause=CAUSE,before=REVISIONS,after=REVISIONS,created=vec(tup(U64,ID)),watch=opt(WATCH),automatic_action=BOOL)
SJ=rec(s.Entry,receipt=RECEIPT,actor=ID,memo=STR,structural=vec(STRUCT),mutations=vec(MUT),queue=vec(EDIT),added_watches=vec(tup(KEY,WATCH)),removed_watches=vec(KEY),economy=ECONOMY)

EntityRow=namedtuple('EntityRow','id kind name created retirement presence origin vitality durability classification')
WorldState=namedtuple('WorldState','revision at next rows')
AgendaState=namedtuple('AgendaState','revision at frontier count limit pending used')
MoneyState=namedtuple('MoneyState','revision currencies accounts journal')
GoodsState=namedtuple('GoodsState','revision resources containers sources recipes journal')
Checkpoint=namedtuple('Checkpoint','world agenda money goods contracts revision baseline baseline_at watches journal')
ROW=rec(EntityRow,id=ID,kind=KIND,name=STR,created=TIME,retirement=opt(RET),presence=opt(PRES),origin=opt(ORIGIN),vitality=opt(VITAL),durability=opt(DUR),classification=opt(CLASS))
WORLD=rec(WorldState,revision=U64,at=TIME,next=U64,rows=vec(ROW))
AGENDA=rec(AgendaState,revision=U64,at=TIME,frontier=opt(tup(TIME,U16,KEY)),count=U64,limit=U64,pending=vec(EVENT),used=setof(KEY))
MONEY=rec(MoneyState,revision=U64,currencies=vec(CURRENCY),accounts=vec(ACCOUNT),journal=vec(LJ))
GOODS=rec(GoodsState,revision=U64,resources=vec(RESOURCE),containers=vec(CONTAINER),sources=vec(SOURCE),recipes=vec(RECIPE),journal=vec(MJ))
CHECKPOINT=rec(Checkpoint,world=WORLD,agenda=AGENDA,money=MONEY,goods=GOODS,contracts=vec(CJ),revision=U64,baseline=REVISIONS,baseline_at=TIME,watches=pairs(KEY,WATCH),journal=vec(SJ))
