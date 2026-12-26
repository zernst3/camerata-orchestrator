"""Creates the storage buckets of the clinic or brings them up to date. Runs before each release."""

import logging

from storage3.types import CreateOrUpdateBucketOptions

from clinic.settings import supabase

log = logging.getLogger("clinic.buckets")

PICTURES = ["image/jpeg", "image/png", "image/webp"]

BUCKETS: dict[str, CreateOrUpdateBucketOptions] = {
    # Portraits of the therapists for the page "Our team".
    "team-portraits": {
        "public": True,
        "file_size_limit": 3 * 1024 * 1024,
        "allowed_mime_types": PICTURES,
    },
    # Clips of the exercises, the same ones as on the website and on the screen in the waiting room.
    "exercises": {
        "public": True,
        "file_size_limit": 40 * 1024 * 1024,
        "allowed_mime_types": [*PICTURES, "video/mp4"],
    },
    # Referrals and scans that patients send in before their first visit.
    "referrals": {
        "public": False,
        "file_size_limit": 15 * 1024 * 1024,
        "allowed_mime_types": ["application/pdf", "image/jpeg", "image/png"],
    },
}


def main() -> None:
    logging.basicConfig(level=logging.INFO)
    present = {bucket.id for bucket in supabase.storage.list_buckets()}
    for name, options in BUCKETS.items():
        if name in present:
            supabase.storage.update_bucket(name, options)
        else:
            supabase.storage.create_bucket(name, options=options)
        log.info("bucket %s is up to date", name)
