CREATE TABLE IF NOT EXISTS roder_tenants (
    tenant TEXT PRIMARY KEY,
    served TIMESTAMPTZ NOT NULL DEFAULT '-infinity',
    concurrency INTEGER CHECK (concurrency > 0),
    max_open INTEGER CHECK (max_open > 0),
    budget BIGINT CHECK (budget >= 0),
    spent BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS roder_open ON roder_durable_runs(tenant)
    WHERE closed_at IS NULL;
CREATE INDEX IF NOT EXISTS roder_due ON roder_durable_runs(tenant,ready_at,id)
    WHERE ready_at IS NOT NULL AND quarantine IS NULL;
-- All claims now constrain tenant. The old global order can scan every other
-- tenant's backlog when a wakeup makes the ready_at statistics stale.
DROP INDEX IF EXISTS roder_durable_ready;
CREATE INDEX IF NOT EXISTS roder_active ON roder_durable_runs(tenant,ready_at)
    WHERE token IS NOT NULL;
INSERT INTO roder_tenants(tenant,spent)
SELECT r.tenant,coalesce(sum(t.cpu_ns),0)
FROM roder_durable_runs r LEFT JOIN roder_durable_transitions t ON t.run=r.id
WHERE NOT EXISTS (SELECT FROM roder_tenants p WHERE p.tenant=r.tenant)
GROUP BY r.tenant ON CONFLICT DO NOTHING;

CREATE OR REPLACE FUNCTION roder_admit() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE cap INTEGER; key TEXT;
BEGIN
    FOR key IN SELECT DISTINCT tenant FROM added ORDER BY tenant LOOP
        INSERT INTO roder_tenants(tenant) VALUES(key) ON CONFLICT DO NOTHING;
        SELECT max_open INTO cap FROM roder_tenants WHERE tenant=key FOR UPDATE;
        IF cap IS NOT NULL AND
            (SELECT count(*) FROM roder_durable_runs WHERE tenant=key AND closed_at IS NULL) > cap
        THEN RAISE EXCEPTION 'tenant open run limit exceeded' USING ERRCODE='P0001'; END IF;
    END LOOP;
    PERFORM pg_notify('roder_ready','');
    RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER roder_admission AFTER INSERT ON roder_durable_runs
    REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION roder_admit();

CREATE OR REPLACE FUNCTION roder_charge() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE charge RECORD;
BEGIN
    FOR charge IN SELECT r.tenant,sum(a.cpu_ns) AS ns FROM added a
        JOIN roder_durable_runs r ON r.id=a.run GROUP BY r.tenant ORDER BY r.tenant
    LOOP
        UPDATE roder_tenants SET spent=spent+charge.ns WHERE tenant=charge.tenant;
    END LOOP;
    RETURN NULL;
END $$;
CREATE OR REPLACE TRIGGER roder_account AFTER INSERT ON roder_durable_transitions
    REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION roder_charge();

CREATE OR REPLACE FUNCTION roder_wake() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('roder_ready','');
    RETURN NULL;
END $$;
CREATE OR REPLACE TRIGGER roder_wake_runs AFTER UPDATE OF ready_at ON roder_durable_runs
    FOR EACH ROW WHEN (NEW.token IS NULL OR NEW.ready_at < OLD.ready_at)
    EXECUTE FUNCTION roder_wake();
CREATE OR REPLACE TRIGGER roder_wake_limits AFTER UPDATE OF concurrency,budget ON roder_tenants
    FOR EACH STATEMENT EXECUTE FUNCTION roder_wake();

-- One tenant per batch. Serialize admission for that tenant, not across the
-- fleet. VOLATILE gives the capacity query a fresh snapshot after locking.
CREATE OR REPLACE FUNCTION roder_pick(n BIGINT, recovery BOOLEAN)
RETURNS TABLE(run_id TEXT,rev BIGINT) LANGUAGE plpgsql VOLATILE ROWS 64 AS $$
DECLARE candidate TEXT; only_choice BOOLEAN; p roder_tenants%ROWTYPE; slots BIGINT;
BEGIN
    FOR candidate,only_choice IN
        SELECT t.tenant,count(*) OVER ()=1 FROM roder_tenants t
        CROSS JOIN LATERAL (
            SELECT ready_at FROM roder_durable_runs
            WHERE tenant=t.tenant AND ready_at<=statement_timestamp()
              AND quarantine IS NULL AND (reserved_revision=revision)=recovery
            ORDER BY ready_at,id LIMIT 1
        ) due
        WHERE (recovery OR t.budget IS NULL OR t.spent<t.budget)
          AND (t.concurrency IS NULL OR t.concurrency>(
              SELECT count(*) FROM roder_durable_runs WHERE tenant=t.tenant
                AND token IS NOT NULL AND ready_at>statement_timestamp()))
        ORDER BY t.served,due.ready_at,t.tenant
    LOOP
        -- Don't queue the whole fleet behind the same oldest tenant.
        -- With no alternative, serialize bursts rather than returning empty.
        IF only_choice THEN
            SELECT * INTO p FROM roder_tenants WHERE tenant=candidate FOR UPDATE;
        ELSE
            SELECT * INTO p FROM roder_tenants WHERE tenant=candidate FOR UPDATE SKIP LOCKED;
            IF NOT FOUND THEN CONTINUE; END IF;
        END IF;
        IF NOT recovery AND p.spent>=p.budget THEN CONTINUE; END IF;
        slots:=n;
        IF p.concurrency IS NOT NULL THEN
            SELECT least(n,p.concurrency-count(*)) INTO slots FROM roder_durable_runs
            WHERE tenant=candidate AND token IS NOT NULL AND ready_at>statement_timestamp();
        END IF;
        IF slots<=0 THEN CONTINUE; END IF;
        RETURN QUERY SELECT id,revision FROM roder_durable_runs
            WHERE tenant=candidate AND ready_at<=statement_timestamp()
              AND quarantine IS NULL AND (reserved_revision=revision)=recovery
            ORDER BY ready_at,id LIMIT slots FOR UPDATE SKIP LOCKED;
        IF FOUND THEN
            UPDATE roder_tenants SET served=clock_timestamp() WHERE tenant=candidate;
            RETURN;
        END IF;
    END LOOP;
END $$;
