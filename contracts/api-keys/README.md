# API key vectors

`vectors.json` fixes the API key format of ADR-0GM5 and ADR-5F8M for every implementation:

- a key is `kz_live_` followed by 32 base62 characters (`[0-9A-Za-z]`), about 190 random bits;
- the **prefix** stored and shown is the first 12 characters;
- the **hash** stored is SHA-256 of the whole key, 64 lowercase hex characters.

The admin backend (`apps/admin/api/test/apikeys.test.ts`) issues keys and `crates/auth` (`crates/auth/tests/vectors.rs`) checks them; both run these vectors. A change here is a change of the contract between them.
