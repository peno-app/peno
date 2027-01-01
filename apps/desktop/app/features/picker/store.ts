import { Models, type Catalogs } from "peno/native";
import { live } from "../../lib/live";

export const catalogs = live<Catalogs>(() => Models.catalogs());
