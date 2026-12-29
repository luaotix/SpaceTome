-- v2 keeps the original item IDs, FTS index, ten ranks and slot references.
CREATE TABLE favorite_labels(
 id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 4294967295),
 position INTEGER NOT NULL UNIQUE, name TEXT NOT NULL UNIQUE
);
CREATE TABLE favorite_meta(
 item INTEGER PRIMARY KEY REFERENCES items ON DELETE CASCADE,
 manual INTEGER NOT NULL DEFAULT 0, important INTEGER NOT NULL DEFAULT 0,
 position INTEGER NOT NULL
);
INSERT INTO favorite_meta(item,position) SELECT id,recent FROM items WHERE starred=1;
CREATE TABLE favorite_links(
 item INTEGER NOT NULL REFERENCES favorite_meta(item) ON DELETE CASCADE,
 label INTEGER NOT NULL REFERENCES favorite_labels(id) ON DELETE CASCADE,
 PRIMARY KEY(item,label)
) WITHOUT ROWID;
CREATE INDEX by_favorite_label ON favorite_links(label,item);
CREATE TABLE collection_origin(
 source TEXT PRIMARY KEY, imported INTEGER NOT NULL, labels INTEGER NOT NULL
);
PRAGMA user_version=2;
