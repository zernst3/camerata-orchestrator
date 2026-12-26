import { useState } from "react";

const PHOTOS = "https://photos.fernhollow-nursery.example";

type Props = {
  /** The name of the photo in the picture service. A plant that is new may have none yet. */
  photo: string | null;
  alt: string;
  width: number;
  height: number;
  /** The first photo of a page is loaded at once, all others when they come near the screen. */
  first?: boolean;
};

function address(photo: string, width: number, height: number): string {
  return `${PHOTOS}/${encodeURIComponent(photo)}?w=${width}&h=${height}&fit=cover&format=auto`;
}

export function PlantPhoto({ photo, alt, width, height, first = false }: Props) {
  const [missing, setMissing] = useState<string | null>(null);
  const shown = photo !== null && photo !== missing;
  return (
    <img
      className="plant-photo"
      src={shown ? address(photo, width, height) : "/leaf.svg"}
      srcSet={shown ? `${address(photo, width, height)} 1x, ${address(photo, width * 2, height * 2)} 2x` : undefined}
      alt={alt}
      width={width}
      height={height}
      loading={first ? "eager" : "lazy"}
      onError={() => setMissing(photo)}
    />
  );
}
