-- Opaque, short-lived invitations for standalone MJOLNIR rooms. No
-- connection_string, public share link, persistent guest IDs or match row.
CREATE TABLE private_rooms (
    digest TEXT PRIMARY KEY NOT NULL CHECK (length(digest) = 64),
    host_user_id TEXT NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
    build TEXT NOT NULL CHECK (length(build) = 64),
    tickets TEXT NOT NULL CHECK (json_array_length(tickets) = 15),
    claims TEXT NOT NULL DEFAULT '[]' CHECK (json_array_length(claims) <= 15),
    expires INTEGER NOT NULL
);

CREATE INDEX private_room_expiry ON private_rooms(expires);
