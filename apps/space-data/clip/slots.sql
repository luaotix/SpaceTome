-- Keep all v2 position numbers and item references. Both the update and
-- pick protocols use u8, with zero reserved for normal history.
CREATE TABLE expanded_slots(
 position INTEGER PRIMARY KEY CHECK(position BETWEEN 1 AND 255),
 item INTEGER NOT NULL REFERENCES items
);
INSERT INTO expanded_slots(position,item) SELECT position,item FROM slots;
DROP TABLE slots;
ALTER TABLE expanded_slots RENAME TO slots;
-- Retention and shelf ordering look up positions by item, not by number.
CREATE INDEX slots_by_item ON slots(item);
PRAGMA user_version=3;
