/** Exit codes and the one error type used to leave a command early. */

export const EXIT_OK = 0;
export const EXIT_PARTIAL = 1;
export const EXIT_USAGE = 2;
export const EXIT_STATE = 3;
export const EXIT_AUTH = 4;
export const EXIT_BUSY = 5;

/** An error that ends the command with a given exit code. */
export class AppError extends Error {
  code: number;

  constructor(code: number, message: string) {
    super(message);
    this.name = "AppError";
    this.code = code;
  }
}

export function usageError(message: string): AppError {
  return new AppError(EXIT_USAGE, message);
}

export function configError(message: string): AppError {
  return new AppError(EXIT_USAGE, `configuration: ${message}`);
}

export function stateError(message: string): AppError {
  return new AppError(EXIT_STATE, `corrupt state: ${message}`);
}

export function authError(message: string): AppError {
  return new AppError(EXIT_AUTH, message);
}

// the order named is unknown or in the wrong state
export function refused(message: string): AppError {
  return new AppError(EXIT_PARTIAL, message);
}
