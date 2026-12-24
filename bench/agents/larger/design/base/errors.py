"""Exit codes and the one error type used to leave a command early."""

EXIT_OK = 0
EXIT_PARTIAL = 1
EXIT_USAGE = 2
EXIT_STATE = 3
EXIT_AUTH = 4
EXIT_BUSY = 5


class AppError(Exception):
    """An error that ends the command with a given exit code."""

    def __init__(self, code, message):
        Exception.__init__(self, message)
        self.code = code
        self.message = message


def usage_error(message):
    return AppError(EXIT_USAGE, message)


def config_error(message):
    return AppError(EXIT_USAGE, "configuration: " + message)


def state_error(message):
    return AppError(EXIT_STATE, "corrupt state: " + message)


def auth_error(message):
    return AppError(EXIT_AUTH, message)


def refused(message):  # the order named is unknown or in the wrong state
    return AppError(EXIT_PARTIAL, message)
