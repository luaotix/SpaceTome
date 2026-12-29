CREATE TABLE action_totals(action_id INTEGER PRIMARY KEY,left_count INTEGER NOT NULL,right_count INTEGER NOT NULL);
INSERT INTO action_totals SELECT action_id,sum(left_count),sum(right_count) FROM space_action_counts GROUP BY action_id;
CREATE TRIGGER action_insert AFTER INSERT ON space_action_counts BEGIN
  INSERT INTO action_totals VALUES(new.action_id,new.left_count,new.right_count)
  ON CONFLICT(action_id) DO UPDATE SET left_count=left_count+new.left_count,right_count=right_count+new.right_count;
END;
CREATE TRIGGER action_update AFTER UPDATE OF left_count,right_count ON space_action_counts BEGIN
  UPDATE action_totals SET left_count=left_count+new.left_count-old.left_count,
      right_count=right_count+new.right_count-old.right_count WHERE action_id=new.action_id;
END;
CREATE TRIGGER action_delete AFTER DELETE ON space_action_counts BEGIN
  UPDATE action_totals SET left_count=left_count-old.left_count,right_count=right_count-old.right_count WHERE action_id=old.action_id;
  DELETE FROM action_totals WHERE action_id=old.action_id AND left_count=0 AND right_count=0;
END;
CREATE INDEX space_changes ON space_versions(revision,day);
CREATE INDEX keyboard_maps ON activity_days(source,day,json_type(body,'$.appStats'));
