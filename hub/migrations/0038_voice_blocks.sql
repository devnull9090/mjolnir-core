-- Only current choices. Removing a block removes the relationship.
-- The primary key also makes a retry safe after a lost response.
CREATE TABLE voice_blocks (
  listener_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  subject_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  PRIMARY KEY (listener_id, subject_id),
  CHECK (listener_id <> subject_id)
) WITHOUT ROWID;
CREATE INDEX idx_voice_blocks_subject ON voice_blocks(subject_id);
