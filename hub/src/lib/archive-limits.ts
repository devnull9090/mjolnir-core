// Both the release form and the API need these limits. Keep the Worker
// scanner and its ZIP dependencies out of the browser bundle.
export const MAX_ARCHIVE_BYTES = 90 * 1024 * 1024;
export const MAX_MULTIPART_ARCHIVE_BYTES = 1024 * 1024 * 1024;
