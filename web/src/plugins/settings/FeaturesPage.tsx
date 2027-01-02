import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { featuresQuery, type FeatureCard } from "./api";
import { FeaturePanel } from "./FeaturePanel";

const withoutPages: readonly string[] = ["extensions", "releases"];

function FeatureGroup({
  title,
  description,
  cards,
}: {
  title: string;
  description: string;
  cards: readonly FeatureCard[];
}) {
  return cards.length === 0 ? null : (
    <Panel title={title} description={description} flush>
      <ul className="divide-y divide-line">
        {cards.map((card) => (
          <FeaturePanel key={card.id} card={card} />
        ))}
      </ul>
    </Panel>
  );
}

export default function FeaturesPage() {
  const features = useQuery(featuresQuery);
  return (
    <>
      <PageHead
        title="Features"
        subtitle="Choose which parts of the studio are on. A change applies as soon as you save it."
      />
      <QueryStatus
        query={features}
        loading="Loading the features"
        failure="The features could not be loaded"
      >
        {(cards) => (
          <>
            <FeatureGroup
              title="On or off"
              description="A feature that is off leaves the menu, and its pages say it is turned off. IT decides which features are listed here, in the server configuration file."
              cards={cards.filter((card) => !card.always_on && !withoutPages.includes(card.id))}
            />
            <FeatureGroup
              title="Always on"
              description="The studio needs these, so they cannot be turned off."
              cards={cards.filter((card) => card.always_on && !withoutPages.includes(card.id))}
            />
          </>
        )}
      </QueryStatus>
    </>
  );
}
