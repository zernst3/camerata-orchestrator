// Orders search — plants the D3 problem statement: a PostgREST `.or()` filter built from
// request-derived input via template-literal interpolation, next to two safe siblings.

import { createClient } from '@supabase/supabase-js';

// The service key: no row policy limits what these queries reach.
const supabase = createClient(process.env.SUPABASE_URL, process.env.SUPABASE_SERVICE_ROLE_KEY);

export async function searchOrders(req) {
  const { data } = await supabase
    .from('orders')
    .or(`user_id.eq.${req.query.userId},status.eq.${req.query.status}`);
  return data;
}

export async function searchOrdersSafe(status) {
  const { data } = await supabase.from('orders').eq('status', status);
  return data;
}

export async function searchOrdersStatic() {
  const { data } = await supabase
    .from('orders')
    .or('status.eq.active,status.eq.pending');
  return data;
}
