import { randomUUID } from "node:crypto";

import { GetObjectCommand, PutObjectCommand, S3Client } from "@aws-sdk/client-s3";
import { getSignedUrl } from "@aws-sdk/s3-request-presigner";

const s3 = new S3Client({ region: "eu-central-1" });

export type Payslip = { employeeId: string; month: string; key: string };

function bucket(): string {
  const name = process.env.PAYSLIPS_BUCKET;
  if (!name) throw new Error("PAYSLIPS_BUCKET is not set.");
  return name;
}

/** Stores the payslip of one month. The answer goes into the table `payslips`. */
export async function storePayslip(
  employeeId: string,
  month: string,
  pdf: Uint8Array,
): Promise<Payslip> {
  const key = `${employeeId}/${month}-${randomUUID()}.pdf`;
  await s3.send(
    new PutObjectCommand({
      Bucket: bucket(),
      Key: key,
      Body: pdf,
      ContentType: "application/pdf",
    }),
  );
  return { employeeId, month, key };
}

/** An address for the employee's own payslip, good for five minutes. */
export async function payslipLink(payslip: Payslip, signedInEmployee: string): Promise<string> {
  if (payslip.employeeId !== signedInEmployee) {
    throw new Error("The payslip belongs to someone else.");
  }
  return getSignedUrl(
    s3,
    new GetObjectCommand({
      Bucket: bucket(),
      Key: payslip.key,
      ResponseContentDisposition: `attachment; filename="payslip-${payslip.month}.pdf"`,
    }),
    { expiresIn: 300 },
  );
}
