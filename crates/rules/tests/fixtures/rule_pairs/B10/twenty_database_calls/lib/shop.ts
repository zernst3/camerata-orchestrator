import { pool } from "./pool";

const PAGE = 50;

export async function latestOrders(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from orders where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the orders");
  }
}

export async function archiveOrder(shopId: string, id: string) {
  try {
    await pool.query("update orders set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the order");
  }
}

export async function latestProducts(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from products where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the products");
  }
}

export async function archiveProduct(shopId: string, id: string) {
  try {
    await pool.query("update products set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the product");
  }
}

export async function latestCustomers(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from customers where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the customers");
  }
}

export async function archiveCustomer(shopId: string, id: string) {
  try {
    await pool.query("update customers set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the customer");
  }
}

export async function latestInvoices(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from invoices where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the invoices");
  }
}

export async function archiveInvoice(shopId: string, id: string) {
  try {
    await pool.query("update invoices set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the invoice");
  }
}

export async function latestCoupons(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from coupons where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the coupons");
  }
}

export async function archiveCoupon(shopId: string, id: string) {
  try {
    await pool.query("update coupons set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the coupon");
  }
}

export async function latestReviews(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from reviews where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the reviews");
  }
}

export async function archiveReview(shopId: string, id: string) {
  try {
    await pool.query("update reviews set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the review");
  }
}

export async function latestSuppliers(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from suppliers where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the suppliers");
  }
}

export async function archiveSupplier(shopId: string, id: string) {
  try {
    await pool.query("update suppliers set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the supplier");
  }
}

export async function latestAddresss(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from addresses where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the addresses");
  }
}

export async function archiveAddress(shopId: string, id: string) {
  try {
    await pool.query("update addresses set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the addresse");
  }
}

export async function latestShipments(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from shipments where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the shipments");
  }
}

export async function archiveShipment(shopId: string, id: string) {
  try {
    await pool.query("update shipments set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the shipment");
  }
}

export async function latestRefunds(shopId: string) {
  try {
    const { rows } = await pool.query(
      "select id, created_at from refunds where shop_id = $1 order by created_at desc limit $2",
      [shopId, PAGE],
    );
    return rows;
  } catch (error) {
    console.error(error);
    throw new Error("could not read the refunds");
  }
}

export async function archiveRefund(shopId: string, id: string) {
  try {
    await pool.query("update refunds set archived_at = now() where shop_id = $1 and id = $2", [shopId, id]);
  } catch (error) {
    console.error(error);
    throw new Error("could not archive the refund");
  }
}
