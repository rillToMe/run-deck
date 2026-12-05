import { ProjectIpcError } from "../../services/tauri";

export function projectErrorMessage(error: unknown): string {
  if (error instanceof ProjectIpcError) {
    switch (error.code) {
      case "invalid_project":
        return "Configuration was rejected. Check required fields, environment names, and service dependencies.";
      case "project_already_exists":
        return "A project with this ID already exists. Close this form and create a new project.";
      case "project_not_found":
        return "This project is no longer available. Refresh the project list.";
      case "persistence_failure":
        return "The project storage operation failed. Try again.";
      case "runtime_busy":
        return "A service operation is already running. Refresh service state before retrying.";
      case "configuration_in_use":
        return "Stop all services before changing or removing this project configuration.";
      case "application_closing":
        return "DevDeck is stopping managed services before closing.";
      case "invalid_service_request":
        return "The service operation is invalid. Refresh the project configuration.";
      case "unsupported_adapter":
        return "This project requires an adapter that is not available yet.";
      case "log_read_failure":
        return "Could not read saved service logs. Refresh logs to retry.";
    }
  }
  return "The request could not be completed. Try again from the DevDeck desktop app.";
}
