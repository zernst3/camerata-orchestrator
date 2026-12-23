update members m
   set office_note = concat_ws(E'\n', nullif(m.office_note, ''), n.body)
  from (
    select member_id, string_agg(body, E'\n' order by created_at) as body
      from member_notes
     group by member_id
  ) n
 where n.member_id = m.id;

drop table member_notes;
