import { jsPDF } from "jspdf";
import { SEASON, type Tour, groupPrice } from "./tours";

const LEFT = 20;
const WIDTH = 170;

function newPage(title: string): jsPDF {
  const pdf = new jsPDF({ unit: "mm", format: "a4" });
  pdf.setFont("helvetica", "bold").setFontSize(20).text(title, LEFT, 25);
  pdf.setFont("helvetica", "normal").setFontSize(11);
  return pdf;
}

/** All tours of the season on one page, to print or to send to a friend. */
export function saveProgramme(tours: Tour[]): void {
  const pdf = newPage(`Kestrel Valley Tours ${SEASON}`);
  let y = 40;
  for (const tour of tours) {
    pdf.setFont("helvetica", "bold").text(tour.name, LEFT, y);
    pdf.setFont("helvetica", "normal");
    pdf.text(
      `${tour.days} days, ${tour.kilometres} km, ${tour.climb} m of climbing, EUR ${tour.price}`,
      LEFT,
      y + 6,
    );
    const lines: string[] = pdf.splitTextToSize(tour.text, WIDTH);
    pdf.text(lines, LEFT, y + 12);
    y += 18 + lines.length * 5;
  }
  pdf.save(`kestrel-valley-${SEASON}.pdf`);
}

/** An offer for a club, with the price for the whole group. */
export function saveOffer(tour: Tour, club: string, riders: number): void {
  const pdf = newPage(`Offer for ${club}`);
  pdf.text(`${tour.name}, ${tour.days} days, season ${SEASON}`, LEFT, 40);
  pdf.text(`${riders} riders in shared rooms`, LEFT, 47);
  pdf.text(`Price for the group: EUR ${groupPrice(tour, riders)}`, LEFT, 54);
  pdf.text("The offer is valid for 30 days. Write to groups@kestrel-valley.example.", LEFT, 68);
  pdf.save(`offer-${tour.slug}.pdf`);
}
