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
    }
  }
  return "The request could not be completed. Try again from the DevDeck desktop app.";
}
