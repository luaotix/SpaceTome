-- Optional, additive v3 extension. Original label positions, membership,
-- favorite metadata and history numbers remain readable by earlier builds.
CREATE TABLE IF NOT EXISTS favorite_label_order(
    label INTEGER PRIMARY KEY REFERENCES favorite_labels(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>0)
);
-- Positive shelves use real label IDs. Zero is all of Wenxia, -1 is
-- starred, -2 is unclassified. All item IDs refer to the shared content.
CREATE TABLE IF NOT EXISTS favorite_order(
    shelf INTEGER NOT NULL CHECK(shelf BETWEEN -2 AND 4294967295),
    item INTEGER NOT NULL REFERENCES favorite_meta(item) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>0),
    PRIMARY KEY(shelf,item)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS by_order_item ON favorite_order(item);
CREATE TRIGGER IF NOT EXISTS forget_label_position AFTER DELETE ON favorite_links
BEGIN
    DELETE FROM favorite_order WHERE shelf=OLD.label AND item=OLD.item;
END;
CREATE TRIGGER IF NOT EXISTS forget_untagged_position AFTER INSERT ON favorite_links
BEGIN
    DELETE FROM favorite_order WHERE shelf=-2 AND item=NEW.item;
END;
CREATE TRIGGER IF NOT EXISTS forget_important_position AFTER UPDATE OF important ON favorite_meta
WHEN OLD.important<>0 AND NEW.important=0
BEGIN
    DELETE FROM favorite_order WHERE shelf=-1 AND item=NEW.item;
END;
