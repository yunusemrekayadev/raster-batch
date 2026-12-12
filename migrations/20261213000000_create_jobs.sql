CREATE TABLE jobs (
    id uuid PRIMARY KEY,
    workspace varchar(64) NOT NULL,
    filename varchar(120) NOT NULL,
    source_bytes bigint NOT NULL CHECK (source_bytes BETWEEN 1 AND 8388608),
    edge int NOT NULL CHECK (edge IN (640, 1280, 1920)),
    formats text[] NOT NULL CHECK (cardinality(formats) BETWEEN 1 AND 3 AND formats <@ ARRAY['webp','jpeg','png']),
    status text NOT NULL DEFAULT 'awaiting' CHECK (status IN ('awaiting','queued','processing','ready','failed')),
    attempts int NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    run_after timestamptz NOT NULL DEFAULT now(),
    lease_until timestamptz,
    lease uuid,
    outputs jsonb NOT NULL DEFAULT '[]',
    error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((status = 'processing') = (lease IS NOT NULL AND lease_until IS NOT NULL))
);

CREATE INDEX jobs_workspace ON jobs(workspace, created_at DESC);
CREATE INDEX jobs_runnable ON jobs(run_after, created_at) WHERE status IN ('queued','processing');
