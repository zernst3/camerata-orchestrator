pub async fn find_org(db: &Db, id: OrgId) -> Result<Org> {
    db.query("select * from orgs where id = $1").bind(id).one().await
}

pub async fn rename_org(db: &Db, id: OrgId, name: &str) -> Result<()> {
    db.query("update orgs set name = $2 where id = $1").bind(id).bind(name).run().await
}
