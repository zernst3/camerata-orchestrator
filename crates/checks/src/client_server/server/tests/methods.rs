//! Which methods one function answers when it gets all of them.

use super::{line, side};

/// The methods of `pages/api/a.ts` with this body.
fn api(body: &str) -> String {
    let side = side(&[
        ("package.json", r#"{"dependencies":{"next":"16"}}"#),
        (
            "pages/api/a.ts",
            &format!("export default async function handler(req, res) {{ {body} }}"),
        ),
    ]);
    let found = line(&side.services[0].routes[0]);
    found.trim_end_matches(" /api/a").to_string()
}

#[test]
fn a_way_out_that_answers_keeps_every_method() {
    for body in [
        "if (req.method === 'POST') return res.json(await create());
         const row = await find(id); return row ? res.json({ row }) : res.status(404).end();",
        "try { if (req.method === 'POST') return res.json(await create());
         return res.json(await list()); } catch (e) { return res.status(400).end(); }",
        "if (req.method !== 'GET') { if (!req.body.name) return res.status(400).end();
         await save(); return res.json({ ok: 1 }); } return res.json(await list());",
        "if (req.method === 'POST') return res.json(await create());
         const row = await find(id); if (row) return res.json(row); return res.status(404).end();",
        "if (req.method !== 'GET' && !open) return res.status(405).end(); return res.json({});",
        "if (req.method === 'DELETE') return res.status(405).end(); return res.json({});",
        "if (req.method === 'POST') { return create(req, res); } return other(req, res);",
        "const { method } = req.body; if (method !== 'POST') return res.status(405).end(); res.json({});",
        "switch (req.method) { case 'GET': return res.json({}); default: return other(req, res); }",
        "if (req.method === 'POST') { save(); }",
        "try { if (req.method !== 'POST') throw new Error('x'); } catch { return res.json({}); }
         return res.json({});",
    ] {
        assert_eq!(api(body), "ANY", "{body}");
    }
}

#[test]
fn a_way_out_that_only_refuses_leaves_the_method_out() {
    for (body, methods) in [
        ("if (req.method !== 'POST') return res.status(405).end(); res.json({});", "POST"),
        (
            "if (req.method !== 'POST') { res.setHeader('Allow', 'POST');
             res.status(405).json({ error: 1 }); return; } res.json({});",
            "POST",
        ),
        (
            "if (req.method === 'GET') return res.json({}); if (req.method === 'PUT') return put(req, res);
             return res.status(404).end();",
            "GET|PUT",
        ),
        (
            "const { method } = req; if (method === 'GET') { return res.json({}); }
             else if (method === 'POST') { return add(req, res); } else { return res.status(405).end(); }",
            "GET|POST",
        ),
        (
            "switch (req.method) { case 'GET': case 'HEAD': return res.json({});
             case 'POST': { await add(); return res.json({}); } default: res.status(405).end(); }",
            "GET|HEAD|POST",
        ),
        ("if (!['GET', 'POST'].includes(req.method)) return res.status(405).end(); res.json({});", "GET|POST"),
        (
            "if (req.method !== 'GET' && req.method !== 'PUT') return no(res); res.json({});
             function no(r) { return r.status(405).end(); }",
            "GET|PUT",
        ),
        (
            "try { if (req.method !== 'POST') throw new Error('no'); return res.json({}); }
             catch (e) { return res.status(500).end(); }",
            "POST",
        ),
    ] {
        assert_eq!(api(body), methods, "{body}");
    }
}
