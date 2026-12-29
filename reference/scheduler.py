"""Deterministic wave scheduler with persistent Python thread pool.
Trusted, side-effect-free handlers. Python GIL limits CPU parallelism; native Rust is intended.
"""
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from components import AccessPlan, ComponentWorld, Scope, component_set
from entities import Kind, MAX


@dataclass(frozen=True)
class Task:
    id: int
    plan: AccessPlan
    handler: object
    scope: Scope = Scope()
    after: tuple = ()
    kind: Kind | None = None
    required: tuple = ()

    def __post_init__(self):
        object.__setattr__(self, 'after', tuple(self.after))
        object.__setattr__(self, 'required', tuple(self.required))


class ScheduleError(ValueError):
    pass


def plan_waves(tasks):
    waiting = {}
    for task in tasks:
        if (type(task) is not Task or type(task.id) is not int or not 1 <= task.id <= MAX
            or type(task.plan) is not AccessPlan or type(task.scope) is not Scope or not callable(task.handler)
            or (task.kind is not None and type(task.kind) is not Kind)
            or any(type(d) is not int or not 1 <= d <= MAX for d in task.after)
            or not component_set(task.required) <= task.plan.reads):
            raise ScheduleError('invalid task')
        if task.id in waiting:
            raise ScheduleError('duplicate task')
        waiting[task.id] = task
    for task in waiting.values():
        if not set(task.after) <= waiting.keys():
            raise ScheduleError('missing dependency')
    done, waves = set(), []
    while waiting:
        wave = []
        for task in (waiting[i] for i in sorted(waiting)):
            if not set(task.after) <= done:
                continue
            if any(t.scope.overlaps(task.scope) and t.plan.conflicts(task.plan) for t in wave):
                continue
            wave.append(task)
        if not wave:
            raise ScheduleError('cycle')
        ids = tuple(t.id for t in wave)
        waves.append(ids)
        for i in ids:
            del waiting[i]
            done.add(i)
    return tuple(waves)


@dataclass(frozen=True)
class WaveReport:
    tasks: tuple
    revision_before: int
    revision_after: int
    changes: int


class RunFailure(RuntimeError):
    def __init__(self, completed, failed_wave, error, task=None):
        super().__init__(str(error))
        self.completed, self.failed_wave, self.error, self.task = tuple(completed), failed_wave, error, task


class Scheduler:
    def __init__(self, workers):
        if type(workers) is not int or not 1 <= workers <= 256:
            raise ScheduleError('worker count')
        self.workers = workers
        self._pool = ThreadPoolExecutor(max_workers=workers, thread_name_prefix='world')
        self._closed = False

    def close(self):
        if not self._closed:
            self._pool.shutdown(wait=True)
            self._closed = True

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def run(self, world, tasks):
        if self._closed:
            raise ScheduleError('closed pool')
        tasks = tuple(tasks)
        try:
            waves = plan_waves(tasks)
            by_id = {t.id:t for t in tasks}
            for t in sorted(tasks,key=lambda x:x.id):
                world.validate_scope(t.scope)
        except Exception as exc:
            raise RunFailure((),None,exc) from exc
        completed = []
        for index,wave in enumerate(waves):
            try:
                revision_before = world.revision
                snapshots = [(i,world.snapshot(by_id[i].plan,by_id[i].kind,by_id[i].required,by_id[i].scope)) for i in wave]
                futures = [(i,self._pool.submit(by_id[i].handler,s)) for i,s in snapshots]
                results, errors = {}, []
                # All jobs are joined, including siblings of a failed job.
                for i,future in futures:
                    try:
                        results[i] = tuple(future.result())
                    except Exception as exc:
                        errors.append((i,exc))
                if errors:
                    i,exc = errors[0]
                    raise RunFailure(completed,index,exc,i) from exc
                changes = world.commit_wave((s,results[i]) for i,s in snapshots)
                completed.append(WaveReport(wave,revision_before,world.revision,changes))
            except RunFailure:
                raise
            except Exception as exc:
                raise RunFailure(completed,index,exc) from exc
        return tuple(completed)
