ALTER TABLE roder_durable_runs
    ADD COLUMN IF NOT EXISTS closed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS archive_after TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS archive_ticket TEXT;

-- Old rows have no trustworthy completion timestamp. Start their retention now.
UPDATE roder_durable_runs SET closed_at=clock_timestamp()
 WHERE closed_at IS NULL AND ready_at IS NULL AND quarantine IS NULL;
CREATE INDEX IF NOT EXISTS roder_archive_review ON roder_durable_runs
 (coalesce(archive_after,closed_at),id)
 WHERE archive_ref IS NULL AND closed_at IS NOT NULL AND quarantine IS NULL
   AND get_byte(NULLIF(state,''::bytea),0) NOT IN (32,33);

-- One new physical key per upload. NULL unlinked_at means a published object.
CREATE TABLE IF NOT EXISTS roder_durable_objects (
    ref TEXT PRIMARY KEY,
    unlinked_at TIMESTAMPTZ DEFAULT clock_timestamp(),
    deleting_at TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS roder_object_due ON roder_durable_objects(unlinked_at)
 WHERE unlinked_at IS NOT NULL;

CREATE OR REPLACE FUNCTION roder_object_link(previous TEXT, incoming TEXT)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF previous IS NOT DISTINCT FROM incoming THEN RETURN; END IF;
    IF incoming LIKE '@blob/v2/%' THEN
        UPDATE roder_durable_objects SET unlinked_at=NULL
         WHERE ref=incoming AND deleting_at IS NULL AND unlinked_at IS NOT NULL;
        IF NOT FOUND THEN RAISE EXCEPTION 'object not available for publication'; END IF;
    END IF;
    IF previous LIKE '@blob/v2/%' THEN
        UPDATE roder_durable_objects SET unlinked_at=clock_timestamp() WHERE ref=previous;
    END IF;
END $$;

CREATE OR REPLACE FUNCTION roder_object_links() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    old_state TEXT;
    new_state TEXT;
BEGIN
    IF TG_ARGV[0]='transition' THEN
        -- Test length first so large inline JSON is never fetched from TOAST.
        IF octet_length(OLD.items)=106 OR octet_length(NEW.items)=106 THEN
            PERFORM roder_object_link(OLD.items, NEW.items);
        END IF;
    ELSE
        IF octet_length(OLD.state)=107 THEN
            IF get_byte(OLD.state,0) IN (32,33) THEN
                old_state := convert_from(substring(OLD.state FROM 2),'UTF8');
            END IF;
        END IF;
        IF octet_length(NEW.state)=107 THEN
            IF get_byte(NEW.state,0) IN (32,33) THEN
                new_state := convert_from(substring(NEW.state FROM 2),'UTF8');
            END IF;
        END IF;
        IF old_state IS NOT NULL OR new_state IS NOT NULL THEN
            PERFORM roder_object_link(old_state,new_state);
        END IF;
        IF octet_length(OLD.request)=106 OR octet_length(NEW.request)=106 THEN
            PERFORM roder_object_link(OLD.request, NEW.request);
        END IF;
        IF OLD.archive_ref IS NOT NULL OR NEW.archive_ref IS NOT NULL THEN
            PERFORM roder_object_link(OLD.archive_ref, NEW.archive_ref);
        END IF;
    END IF;
    RETURN NULL;
END $$;
CREATE OR REPLACE TRIGGER roder_run_objects
AFTER INSERT OR DELETE OR UPDATE OF state,request,archive_ref ON roder_durable_runs
FOR EACH ROW EXECUTE FUNCTION roder_object_links('run');
CREATE OR REPLACE TRIGGER roder_transition_objects
AFTER INSERT OR DELETE OR UPDATE OF items ON roder_durable_transitions
FOR EACH ROW EXECUTE FUNCTION roder_object_links('transition');
