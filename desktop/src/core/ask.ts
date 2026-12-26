/** How the link words a call whose connection ended before the answer came. */
const LOST = "connection lost";
const AGAIN_AFTER = 500;

/**
 * Asks once more when the connection ended meanwhile, as when a phone moves from Wi-Fi to its cable:
 * it stays online, so nothing else would ask again. Only for questions, which may be asked twice.
 */
export async function ask<T>(question: () => Promise<T>, wait = AGAIN_AFTER): Promise<T> {
  try {
    return await question();
  } catch (error) {
    if (!String(error).includes(LOST)) throw error;
    await new Promise((resolve) => setTimeout(resolve, wait));
    return question();
  }
}
