import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { PageHead } from "../../ui/PageHead";
import { featuresQuery } from "./api";
import { FeaturePanel } from "./FeaturePanel";

export default function FeaturesPage() {
  const features = useQuery(featuresQuery);
  return (
    <>
      <PageHead
        title="Features"
        subtitle="Turn parts of the studio on or off and choose who may use them. Which features are available is set in the server configuration file (ask IT to change it); this page decides whether each one is on. Changes apply straight away, with no restart."
      />
      <QueryStatus
        query={features}
        loading="Loading the features"
        failure="The features could not be loaded"
      >
        {(cards) => (
          <div className="grid gap-4 lg:grid-cols-2">
            {cards.map((card) => (
              <FeaturePanel key={card.id} card={card} />
            ))}
          </div>
        )}
      </QueryStatus>
    </>
  );
}
